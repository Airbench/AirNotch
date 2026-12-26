use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::Interface;
use windows::Foundation::TypedEventHandler;
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::{Buffer, InputStreamOptions};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_MEDIA_UPDATE: u32 = WM_APP + 1;
const SEEK_STEP_TICKS: i64 = 10 * 10_000_000; // 10 seconds in 100-ns ticks
const FILETIME_UNIX_DIFF_TICKS: i64 = 116_444_736_000_000_000; // 1601-01-01 to 1970-01-01 in 100-ns ticks

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RepeatMode {
    #[default]
    None,
    List,
    Track,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionInfo {
    pub app_id: String,
    pub app_name: String,
    pub is_spotify: bool,
    pub is_playing: bool,
    pub title: String,
    pub artist: String,
    pub art_version: u64,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    pub is_shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub position_ticks: i64,
    pub end_ticks: i64,
    pub last_updated_ticks: i64,
    pub volume: Option<u8>,
}

impl SessionInfo {
    pub fn current_position_ticks(&self) -> i64 {
        if self.end_ticks <= 0 {
            return 0;
        }
        if self.is_playing && self.last_updated_ticks > 0 {
            let elapsed = (now_universal_ticks() - self.last_updated_ticks).max(0);
            (self.position_ticks + elapsed).clamp(0, self.end_ticks)
        } else {
            self.position_ticks.clamp(0, self.end_ticks)
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaState {
    pub sessions: Vec<SessionInfo>,
}

impl MediaState {
    pub fn has_session(&self) -> bool {
        !self.sessions.is_empty()
    }

    pub fn any_playing(&self) -> bool {
        self.sessions.iter().any(|s| s.is_playing)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MediaAction {
    TogglePlayPause,
    NextOrSeek,
    PrevOrSeek,
    SeekTo(i64),
    SeekRelative(i64),
    SetVolume(u8),
    ToggleShuffle,
    CycleRepeat,
    FocusApp,
}

#[derive(Debug, Clone, Copy)]
pub struct MediaCommand {
    pub session_index: usize,
    pub action: MediaAction,
}

pub struct MediaController {
    state: Arc<Mutex<MediaState>>,
    art_store: Arc<Mutex<HashMap<u64, Vec<u8>>>>,
    dismissed: Arc<Mutex<HashMap<String, String>>>,
    pending_seek: Arc<Mutex<HashMap<String, (i64, i64, u64)>>>,
    pending_vol: Arc<Mutex<HashMap<String, (u8, u64)>>>,
    swapped: Arc<AtomicBool>,
    cmd_tx: mpsc::Sender<MediaCommand>,
}

impl MediaController {
    pub fn start(hwnd: HWND) -> Self {
        let state = Arc::new(Mutex::new(MediaState::default()));
        let art_store = Arc::new(Mutex::new(HashMap::new()));
        let dismissed = Arc::new(Mutex::new(HashMap::new()));
        let pending_seek = Arc::new(Mutex::new(HashMap::new()));
        let pending_vol = Arc::new(Mutex::new(HashMap::new()));
        let swapped = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = mpsc::channel::<MediaCommand>();
        let (wake_tx, wake_rx) = mpsc::channel::<()>();

        let state_for_cmd = Arc::clone(&state);
        let state_for_events = Arc::clone(&state);
        let art_for_events = Arc::clone(&art_store);
        let dismissed_for_events = Arc::clone(&dismissed);
        let pending_seek_for_events = Arc::clone(&pending_seek);
        let pending_vol_for_events = Arc::clone(&pending_vol);
        let swapped_for_events = Arc::clone(&swapped);
        let wake_for_cmd = wake_tx.clone();
        let hwnd_raw = hwnd.0 as isize;

        // Dedicated non-blocking command executor thread
        thread::spawn(move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let Ok(manager) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.get())
            else {
                return;
            };

            while let Ok(cmd) = cmd_rx.recv() {
                let target_app_id = {
                    let guard = state_for_cmd.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .sessions
                        .get(cmd.session_index)
                        .map(|s| s.app_id.clone())
                };
                if let Some(app_id) = target_app_id {
                    execute_command(&manager, &app_id, cmd.action);
                    let _ = wake_for_cmd.send(());
                }
            }
        });

        // Event-driven SMTC listener thread
        thread::spawn(move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let Ok(manager) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .and_then(|op| op.get())
            else {
                return;
            };

            let wake_sc = wake_tx.clone();
            let _ = manager.CurrentSessionChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSessionManager,
                CurrentSessionChangedEventArgs,
            >::new(move |_, _| {
                let _ = wake_sc.send(());
                Ok(())
            }));

            let wake_sessions = wake_tx.clone();
            let _ = manager.SessionsChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSessionManager,
                SessionsChangedEventArgs,
            >::new(move |_, _| {
                let _ = wake_sessions.send(());
                Ok(())
            }));

            // Keep live COM session objects alive so WinRT MediaPropertiesChanged / PlaybackInfoChanged
            // event handlers stay permanently subscribed (dropping a session immediately unhooks its events!).
            let mut hooked_sessions: HashMap<String, GlobalSystemMediaTransportControlsSession> =
                HashMap::new();
            let mut art_keys: HashMap<String, (String, u64)> = HashMap::new();
            let mut known_durations: HashMap<String, (String, i64)> = HashMap::new();
            let mut next_art_version = 1u64;

            loop {
                let sessions = collect_sessions(&manager);
                let active_app_ids: Vec<String> = sessions
                    .iter()
                    .filter_map(|s| s.SourceAppUserModelId().ok().map(|id| id.to_string()))
                    .filter(|id| !id.is_empty())
                    .collect();
                hooked_sessions.retain(|id, _| active_app_ids.contains(id));

                for session in &sessions {
                    let app_id = session
                        .SourceAppUserModelId()
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    if !app_id.is_empty() && !hooked_sessions.contains_key(&app_id) {
                        let wake_pb = wake_tx.clone();
                        let _ = session.PlaybackInfoChanged(&TypedEventHandler::<
                            GlobalSystemMediaTransportControlsSession,
                            PlaybackInfoChangedEventArgs,
                        >::new(move |_, _| {
                            let _ = wake_pb.send(());
                            Ok(())
                        }));
                        let wake_mp = wake_tx.clone();
                        let _ = session.MediaPropertiesChanged(&TypedEventHandler::<
                            GlobalSystemMediaTransportControlsSession,
                            MediaPropertiesChangedEventArgs,
                        >::new(move |_, _| {
                            let _ = wake_mp.send(());
                            Ok(())
                        }));
                        let wake_tl = wake_tx.clone();
                        let _ = session.TimelinePropertiesChanged(&TypedEventHandler::<
                            GlobalSystemMediaTransportControlsSession,
                            TimelinePropertiesChangedEventArgs,
                        >::new(move |_, _| {
                            let _ = wake_tl.send(());
                            Ok(())
                        }));
                        hooked_sessions.insert(app_id, session.clone());
                    }
                }

                let now_m = now_ms();
                let mut infos = Vec::new();
                for session in sessions.into_iter() {
                    let app_id_peek = session
                        .SourceAppUserModelId()
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    let is_seeking = pending_seek_for_events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&app_id_peek)
                        .map(|&(_, _, exp)| now_m < exp)
                        .unwrap_or(false);

                    if let Some(mut info) = read_session_info(
                        &session,
                        &mut art_keys,
                        &mut known_durations,
                        &mut next_art_version,
                        &art_for_events,
                        is_seeking,
                    ) {
                        // Respect recent user seek / volume overrides so async lag never snaps UI back
                        {
                            let mut ps = pending_seek_for_events.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(&(pos, upd, exp)) = ps.get(&info.app_id) {
                                if now_m < exp {
                                    info.position_ticks = pos;
                                    info.last_updated_ticks = upd;
                                } else {
                                    ps.remove(&info.app_id);
                                }
                            }
                        }
                        {
                            let mut pv = pending_vol_for_events.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(&(pct, exp)) = pv.get(&info.app_id) {
                                if now_m < exp {
                                    info.volume = Some(pct);
                                } else {
                                    pv.remove(&info.app_id);
                                }
                            }
                        }

                        let key = format!("{}|{}", info.title, info.artist);
                        let is_dismissed = {
                            let mut d = dismissed_for_events.lock().unwrap_or_else(|e| e.into_inner());
                            if info.is_playing {
                                d.remove(&info.app_id);
                                false
                            } else if let Some(prev_key) = d.get(&info.app_id) {
                                if *prev_key == key {
                                    true
                                } else {
                                    d.remove(&info.app_id);
                                    false
                                }
                            } else {
                                false
                            }
                        };
                        if !is_dismissed {
                            infos.push(info);
                            if infos.len() >= 2 {
                                break;
                            }
                        }
                    }
                }

                {
                    let active_versions: Vec<u64> = infos.iter().map(|i| i.art_version).collect();
                    let mut store = art_for_events.lock().unwrap_or_else(|e| e.into_inner());
                    store.retain(|ver, _| active_versions.contains(ver));
                }

                if infos.len() >= 2 && swapped_for_events.load(Ordering::Relaxed) {
                    infos.swap(0, 1);
                }

                let next_state = MediaState { sessions: infos };
                let changed = {
                    let mut guard = state_for_events.lock().unwrap_or_else(|e| e.into_inner());
                    if *guard != next_state {
                        *guard = next_state;
                        true
                    } else {
                        false
                    }
                };

                if changed {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_MEDIA_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }

                let _ = wake_rx.recv_timeout(Duration::from_millis(350));
                while wake_rx.try_recv().is_ok() {}
            }
        });

        Self {
            state,
            art_store,
            dismissed,
            pending_seek,
            pending_vol,
            swapped,
            cmd_tx,
        }
    }

    pub fn dismiss_session(&self, session_index: usize) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(info) = guard.sessions.get(session_index).cloned() {
            let key = format!("{}|{}", info.title, info.artist);
            self.dismissed.lock().unwrap_or_else(|e| e.into_inner()).insert(info.app_id, key);
            guard.sessions.remove(session_index);
        }
    }

    pub fn swap_sessions(&self) {
        let prev = self.swapped.load(Ordering::Relaxed);
        self.swapped.store(!prev, Ordering::Relaxed);
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.sessions.len() >= 2 {
            guard.sessions.swap(0, 1);
        }
    }

    pub fn snapshot(&self) -> MediaState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn take_art(&self, version: u64) -> Option<Vec<u8>> {
        if version == 0 {
            return None;
        }
        self.art_store.lock().unwrap_or_else(|e| e.into_inner()).get(&version).cloned()
    }

    pub fn send(&self, cmd: MediaCommand) {
        let now_u = now_universal_ticks();
        let exp = now_ms() + 1400;

        match cmd.action {
            MediaAction::TogglePlayPause => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = guard.sessions.get_mut(cmd.session_index) {
                    let cur = s.current_position_ticks();
                    s.position_ticks = cur;
                    s.last_updated_ticks = now_u;
                    s.is_playing = !s.is_playing;
                }
            }
            MediaAction::SeekTo(ticks) => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = guard.sessions.get_mut(cmd.session_index) {
                    let clamped = ticks.clamp(0, s.end_ticks.max(0));
                    s.position_ticks = clamped;
                    s.last_updated_ticks = now_u;
                    self.pending_seek
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(s.app_id.clone(), (clamped, now_u, exp));
                }
            }
            MediaAction::SetVolume(pct) => {
                let clamped = pct.min(100);
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = guard.sessions.get_mut(cmd.session_index) {
                    s.volume = Some(clamped);
                    self.pending_vol
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(s.app_id.clone(), (clamped, exp));
                }
            }
            MediaAction::SeekRelative(delta_secs) => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = guard.sessions.get_mut(cmd.session_index) {
                    let cur = s.current_position_ticks();
                    let next = (cur + delta_secs * 10_000_000).clamp(0, s.end_ticks.max(0));
                    s.position_ticks = next;
                    s.last_updated_ticks = now_u;
                    self.pending_seek
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(s.app_id.clone(), (next, now_u, exp));
                }
            }
            MediaAction::ToggleShuffle => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = guard.sessions.get_mut(cmd.session_index) {
                    s.is_shuffle = !s.is_shuffle;
                }
            }
            MediaAction::CycleRepeat => {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(s) = guard.sessions.get_mut(cmd.session_index) {
                    s.repeat_mode = match s.repeat_mode {
                        RepeatMode::None => RepeatMode::List,
                        RepeatMode::List => RepeatMode::Track,
                        RepeatMode::Track => RepeatMode::None,
                    };
                }
            }
            _ => {}
        }
        let _ = self.cmd_tx.send(cmd);
    }
}

fn collect_sessions(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Vec<GlobalSystemMediaTransportControlsSession> {
    let mut list = Vec::new();
    let Ok(sessions) = manager.GetSessions() else {
        if let Ok(cur) = manager.GetCurrentSession() {
            list.push(cur);
        }
        return list;
    };

    let count = sessions.Size().unwrap_or(0);
    for i in 0..count {
        if let Ok(s) = sessions.GetAt(i) {
            list.push(s);
        }
    }

    list.sort_by_key(|s| {
        s.SourceAppUserModelId()
            .map(|x| x.to_string())
            .unwrap_or_default()
    });

    list
}

fn current_session_pos_ticks(session: &GlobalSystemMediaTransportControlsSession, is_playing: bool) -> (i64, i64) {
    let Ok(tl) = session.GetTimelineProperties() else {
        return (0, i64::MAX);
    };
    let start = tl.StartTime().map(|s| s.Duration).unwrap_or(0);
    let end = (tl.EndTime().map(|e| e.Duration).unwrap_or(i64::MAX) - start).max(0);
    let base_pos = (tl.Position().map(|p| p.Duration).unwrap_or(0) - start).max(0);
    let updated = tl.LastUpdatedTime().map(|t| t.UniversalTime).unwrap_or(0);
    let cur = if is_playing && updated > 0 {
        let elapsed = (now_universal_ticks() - updated).max(0);
        (base_pos + elapsed).min(end)
    } else {
        base_pos.min(end)
    };
    (cur, start)
}

fn execute_command(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    target_app_id: &str,
    action: MediaAction,
) {
    let sessions = collect_sessions(manager);
    let Some(session) = sessions.into_iter().find(|s| {
        s.SourceAppUserModelId()
            .map(|id| id.to_string() == target_app_id)
            .unwrap_or(false)
    }) else {
        return;
    };

    let pb = session.GetPlaybackInfo().ok();
    let is_playing = pb
        .as_ref()
        .and_then(|p| p.PlaybackStatus().ok())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);
    let controls = pb.as_ref().and_then(|p| p.Controls().ok());
    let can_next = controls
        .as_ref()
        .and_then(|c| c.IsNextEnabled().ok())
        .unwrap_or(true);
    let can_prev = controls
        .as_ref()
        .and_then(|c| c.IsPreviousEnabled().ok())
        .unwrap_or(true);
    let can_seek = controls
        .as_ref()
        .and_then(|c| c.IsPlaybackPositionEnabled().ok())
        .unwrap_or(false);

    match action {
        MediaAction::TogglePlayPause => {
            let _ = session.TryTogglePlayPauseAsync();
        }
        MediaAction::NextOrSeek => {
            if can_next {
                let _ = session.TrySkipNextAsync();
            } else if can_seek {
                let (cur, start) = current_session_pos_ticks(&session, is_playing);
                let _ = session.TryChangePlaybackPositionAsync(start + cur + SEEK_STEP_TICKS);
            } else {
                let _ = session.TrySkipNextAsync();
            }
        }
        MediaAction::PrevOrSeek => {
            if can_prev {
                let _ = session.TrySkipPreviousAsync();
            } else if can_seek {
                let (cur, start) = current_session_pos_ticks(&session, is_playing);
                let target = (cur - SEEK_STEP_TICKS).max(0);
                let _ = session.TryChangePlaybackPositionAsync(start + target);
            } else {
                let _ = session.TrySkipPreviousAsync();
            }
        }
        MediaAction::SeekTo(target_ticks) => {
            if can_seek {
                let start = session
                    .GetTimelineProperties()
                    .and_then(|tl| tl.StartTime())
                    .map(|s| s.Duration)
                    .unwrap_or(0);
                let _ = session.TryChangePlaybackPositionAsync(start + target_ticks.max(0));
            }
        }
        MediaAction::SeekRelative(delta_secs) => {
            if can_seek {
                let (cur, start) = current_session_pos_ticks(&session, is_playing);
                let max_end = session
                    .GetTimelineProperties()
                    .and_then(|tl| tl.EndTime())
                    .map(|e| (e.Duration - start).max(0))
                    .unwrap_or(i64::MAX);
                let target = (cur + delta_secs * 10_000_000).clamp(0, max_end);
                let _ = session.TryChangePlaybackPositionAsync(start + target);
            }
        }
        MediaAction::SetVolume(pct) => {
            let _ = crate::volume::set_app_volume(target_app_id, (pct.min(100) as f32) / 100.0);
        }
        MediaAction::ToggleShuffle => {
            let cur = pb
                .as_ref()
                .and_then(|p| p.IsShuffleActive().ok())
                .and_then(|r| r.Value().ok())
                .unwrap_or(false);
            let _ = session.TryChangeShuffleActiveAsync(!cur);
        }
        MediaAction::CycleRepeat => {
            let cur = pb
                .as_ref()
                .and_then(|p| p.AutoRepeatMode().ok())
                .and_then(|r| r.Value().ok())
                .unwrap_or(MediaPlaybackAutoRepeatMode::None);
            let next = match cur {
                MediaPlaybackAutoRepeatMode::None => MediaPlaybackAutoRepeatMode::List,
                MediaPlaybackAutoRepeatMode::List => MediaPlaybackAutoRepeatMode::Track,
                _ => MediaPlaybackAutoRepeatMode::None,
            };
            let _ = session.TryChangeAutoRepeatModeAsync(next);
        }
        MediaAction::FocusApp => {
            crate::volume::focus_app_window(target_app_id);
        }
    }
}

fn read_session_info(
    session: &GlobalSystemMediaTransportControlsSession,
    art_keys: &mut HashMap<String, (String, u64)>,
    known_durations: &mut HashMap<String, (String, i64)>,
    next_art_version: &mut u64,
    art_store: &Arc<Mutex<HashMap<u64, Vec<u8>>>>,
    is_seeking: bool,
) -> Option<SessionInfo> {
    let app_id = session
        .SourceAppUserModelId()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let ident = crate::volume::resolve_app_identity(&app_id);

    let pb = session.GetPlaybackInfo().ok();
    let status = pb.as_ref().and_then(|p| p.PlaybackStatus().ok());
    if matches!(
        status,
        Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed)
    ) {
        return None;
    }
    if !is_seeking
        && matches!(
            status,
            Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped)
        )
    {
        return None;
    }

    let is_playing =
        status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    let is_changing =
        status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing);

    let controls = pb.as_ref().and_then(|p| p.Controls().ok());
    let can_play = controls
        .as_ref()
        .and_then(|c| c.IsPlayEnabled().ok())
        .unwrap_or(true);
    let can_pause = controls
        .as_ref()
        .and_then(|c| c.IsPauseEnabled().ok())
        .unwrap_or(true);
    if !is_playing && !is_changing && !is_seeking && !can_play && !can_pause {
        return None;
    }
    let can_next = controls
        .as_ref()
        .and_then(|c| c.IsNextEnabled().ok())
        .unwrap_or(true);
    let can_prev = controls
        .as_ref()
        .and_then(|c| c.IsPreviousEnabled().ok())
        .unwrap_or(true);
    let can_seek = controls
        .as_ref()
        .and_then(|c| c.IsPlaybackPositionEnabled().ok())
        .unwrap_or(false);

    let props = session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.get())
        .ok()?;
    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();

    if title.is_empty() && artist.is_empty() && !is_playing {
        return None;
    }

    let tl = session.GetTimelineProperties().ok();
    let start_ticks = tl
        .as_ref()
        .and_then(|t| t.StartTime().ok())
        .map(|s| s.Duration)
        .unwrap_or(0);
    let position_ticks = (tl
        .as_ref()
        .and_then(|t| t.Position().ok())
        .map(|p| p.Duration)
        .unwrap_or(0)
        - start_ticks)
        .max(0);
    let mut end_ticks = (tl
        .as_ref()
        .and_then(|t| t.EndTime().ok())
        .map(|e| e.Duration)
        .unwrap_or(0)
        - start_ticks)
        .max(0);
    let last_updated_ticks = tl
        .as_ref()
        .and_then(|t| t.LastUpdatedTime().ok())
        .map(|u| u.UniversalTime)
        .unwrap_or(0);

    let key = format!("{title}|{artist}");
    if end_ticks > 0 {
        known_durations.insert(app_id.clone(), (key.clone(), end_ticks));
    } else if let Some((prev_key, prev_end)) = known_durations.get(&app_id) {
        // Browsers momentarily report EndTime=0 while seeking/buffering the same video
        if *prev_key == key {
            end_ticks = *prev_end;
        }
    }

    if ident.is_browser && !is_playing && !is_changing && !is_seeking {
        if title.eq_ignore_ascii_case("YouTube") || end_ticks <= 0 {
            return None;
        }
    }

    let art_version = match art_keys.get(&app_id) {
        Some((prev_key, ver)) if *prev_key == key => *ver,
        _ => {
            let ver = *next_art_version;
            *next_art_version += 1;
            art_keys.insert(app_id.clone(), (key, ver));
            if let Some(bytes) = props
                .Thumbnail()
                .ok()
                .and_then(|thumb| read_thumbnail_bytes(&thumb))
            {
                art_store.lock().unwrap_or_else(|e| e.into_inner()).insert(ver, bytes);
            }
            ver
        }
    };

    let volume = crate::volume::get_app_volume(&app_id).map(|v| (v * 100.0).round() as u8);
    // Show Shuffle/Repeat for all native desktop music apps (Spotify, Apple Music, Tidal, Deezer, VLC, etc.),
    // while keeping web browsers (YouTube/Zen/Chrome/Edge) uncluttered.
    let is_spotify = !ident.is_browser;
    let is_shuffle = pb
        .as_ref()
        .and_then(|p| p.IsShuffleActive().ok())
        .and_then(|r| r.Value().ok())
        .unwrap_or(false);
    let repeat_mode = match pb
        .as_ref()
        .and_then(|p| p.AutoRepeatMode().ok())
        .and_then(|r| r.Value().ok())
    {
        Some(MediaPlaybackAutoRepeatMode::List) => RepeatMode::List,
        Some(MediaPlaybackAutoRepeatMode::Track) => RepeatMode::Track,
        _ => RepeatMode::None,
    };
    let app_name = ident
        .display_name
        .unwrap_or_else(|| fallback_app_name(&app_id).to_string());

    Some(SessionInfo {
        app_id,
        app_name,
        is_spotify,
        is_playing,
        title,
        artist,
        art_version,
        can_next,
        can_prev,
        can_seek,
        is_shuffle,
        repeat_mode,
        position_ticks,
        end_ticks,
        last_updated_ticks,
        volume,
    })
}

fn fallback_app_name(app_id: &str) -> &str {
    let lower = app_id.to_ascii_lowercase();
    if lower.contains("spotify") {
        "Spotify"
    } else if lower.contains("chrome") {
        "Chrome"
    } else if lower.contains("msedge") {
        "Edge"
    } else if lower.contains("firefox") {
        "Firefox"
    } else {
        "Medya"
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn now_universal_ticks() -> i64 {
    let unix_100ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_nanos() / 100) as i64)
        .unwrap_or(0);
    unix_100ns + FILETIME_UNIX_DIFF_TICKS
}

fn read_thumbnail_bytes(
    thumb: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<Vec<u8>> {
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let raw_size = stream.Size().ok()?;
    if raw_size == 0 || raw_size > 4 * 1024 * 1024 {
        let _ = stream.cast::<windows::Foundation::IClosable>().map(|c| c.Close());
        return None;
    }
    let size = raw_size as u32;
    let buffer = Buffer::Create(size).ok()?;
    stream
        .ReadAsync(&buffer, size, InputStreamOptions::None)
        .ok()?
        .get()
        .ok()?;

    let reader = windows::Storage::Streams::DataReader::FromBuffer(&buffer).ok()?;
    let len = reader.UnconsumedBufferLength().ok()? as usize;
    let mut bytes = vec![0u8; len];
    reader.ReadBytes(&mut bytes).ok()?;
    let _ = stream.cast::<windows::Foundation::IClosable>().map(|c| c.Close());
    Some(bytes)
}
