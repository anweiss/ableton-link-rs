//! The public LinkAudio API.
//!
//! Ported from upstream `ableton/LinkAudio.hpp`. [`LinkAudio`] provides the
//! full [`BasicLink`] functionality plus audio sharing: channels are published
//! with a [`LinkAudioSink`] and consumed with a [`LinkAudioSource`]. Audio
//! buffers are interleaved 16-bit signed samples, and the Link beat grid plus
//! quantum are used to align audio coming from different peers.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddrV4},
    ops::Deref,
    sync::Arc,
    time::Duration as StdDuration,
};

use local_ip_address::list_afinet_netifas;

use crate::link::{
    beats::Beats,
    phase::{from_phase_encoded_beats, to_phase_encoded_beats},
    BasicLink, SessionState,
};

use super::{
    beat_time_mapping::beat_at_global_beat,
    buffer::BufferInfo,
    channels::Channel,
    engine::{AudioEngine, ChannelsChangedCallback},
    payload::Id,
    sink::{Sink, SinkBufferHandle},
    source::Source,
};

/// How often the LinkAudio engine is refreshed with the peers and endpoints
/// discovered by Link Classic.
const PEER_SYNC_PERIOD: StdDuration = StdDuration::from_millis(250);

/// Link with audio sharing.
///
/// `LinkAudio` derefs to [`BasicLink`], so the read-only parts of the Link API
/// are available on it directly. The parts of `BasicLink` that take `&mut self`
/// — [`LinkAudio::enable`], [`LinkAudio::disable`], the callback setters,
/// [`LinkAudio::enable_start_stop_sync`], [`LinkAudio::enable_arrangement_sync`] and
/// [`LinkAudio::commit_app_session_state`] — are forwarded explicitly rather
/// than through `DerefMut`. That is deliberate: audio sharing may only run
/// while Link itself is enabled, and a public `DerefMut` would hand out a
/// `&mut BasicLink` on which `disable` could be called directly, disabling Link
/// while the peer-sync task and this peer's announced audio endpoint stayed
/// live.
///
/// Use [`LinkAudio::enable_link_audio`] to start sharing audio.
pub struct LinkAudio {
    link: BasicLink,
    engine: Arc<AudioEngine>,
    sync_task: Option<tokio::task::JoinHandle<()>>,
    /// Whether the application asked for audio sharing via
    /// [`LinkAudio::enable_link_audio`]. Audio is only *effectively* running
    /// while this is also true and the underlying [`BasicLink`] is enabled —
    /// see [`LinkAudio::update_is_link_audio_enabled`].
    audio_enabled_by_user: bool,
}

impl LinkAudio {
    /// Constructs a LinkAudio instance with an initial tempo and the local peer
    /// name used for identification in the session. Names longer than 256
    /// bytes are truncated.
    pub async fn new(bpm: f64, name: impl Into<String>) -> std::io::Result<Self> {
        let link = BasicLink::new(bpm).await?;
        let addr = local_ipv4()?;
        let node_id = link.controller().node_id();
        let session_id = link.controller().session_id();
        let name = name.into();
        let engine = Arc::new(
            link.controller()
                .spawn_on_io(async move {
                    let engine = AudioEngine::new(addr, node_id, session_id, name).await?;
                    engine.end_peer_sync();
                    Ok::<_, std::io::Error>(engine)
                })
                .await
                .map_err(|error| {
                    std::io::Error::other(format!("LinkAudio startup failed: {error}"))
                })??,
        );

        Ok(LinkAudio {
            link,
            engine,
            sync_task: None,
            audio_enabled_by_user: false,
        })
    }

    /// Is audio sharing currently enabled? Reflects the request made through
    /// [`LinkAudio::enable_link_audio`], regardless of whether the underlying
    /// [`BasicLink`] is itself enabled.
    pub fn is_link_audio_enabled(&self) -> bool {
        self.audio_enabled_by_user
    }

    /// Enables or disables audio sharing. While enabled, this peer's audio
    /// endpoint is announced to the session in the Link `aep4` payload entry
    /// and peers' endpoints are tracked.
    ///
    /// Audio sharing only actually runs while the underlying [`BasicLink`] is
    /// also enabled: disabling Link (see [`LinkAudio::disable`]) stops audio
    /// too, and re-enabling Link resumes it if this is still `true`. Ported
    /// from upstream's `fcaefc6d3bec` ("Set LinkAudio to disabled when Link is
    /// disabled").
    pub fn enable_link_audio(&mut self, enable: bool) {
        if enable == self.audio_enabled_by_user {
            return;
        }

        self.audio_enabled_by_user = enable;
        self.update_is_link_audio_enabled();
    }

    /// Whether audio sharing is actually running: requested by the
    /// application *and* the underlying [`BasicLink`] is enabled.
    fn is_link_audio_effectively_enabled(&self) -> bool {
        self.sync_task.is_some()
    }

    /// Starts or stops audio sharing to match `audio_enabled_by_user &&
    /// self.link.is_enabled()`, mirroring upstream's
    /// `updateIsLinkAudioEnabled`.
    fn update_is_link_audio_enabled(&mut self) {
        let should_be_enabled = self.audio_enabled_by_user && self.link.is_enabled();

        if should_be_enabled == self.is_link_audio_effectively_enabled() {
            return;
        }

        if should_be_enabled {
            let epoch = self.engine.begin_peer_sync();
            self.link
                .controller()
                .set_audio_endpoint(Some(self.engine.endpoint()));
            self.sync_task = Some(self.spawn_peer_sync(epoch));
        } else {
            self.stop_audio_sharing();
        }
    }

    /// Withdraws the audio endpoint and stops the peer-sync task, leaving
    /// `audio_enabled_by_user` alone so a later
    /// [`LinkAudio::update_is_link_audio_enabled`] can resume sharing.
    /// Synchronous and idempotent, so it can run before an await point.
    fn stop_audio_sharing(&mut self) {
        self.link.controller().set_audio_endpoint(None);
        if let Some(task) = self.sync_task.take() {
            task.abort();
        }
        self.engine.end_peer_sync();
    }

    /// Enables discovery and dispatch on the underlying [`BasicLink`], and
    /// resumes audio sharing if [`LinkAudio::enable_link_audio`] had been
    /// requested while Link was disabled.
    pub async fn enable(&mut self) {
        self.link.enable().await;
        self.update_is_link_audio_enabled();
    }

    /// Disables discovery and dispatch on the underlying [`BasicLink`]. Audio
    /// sharing is stopped for as long as Link remains disabled, even if it
    /// was requested via [`LinkAudio::enable_link_audio`]; a later
    /// [`LinkAudio::enable`] resumes it.
    pub async fn disable(&mut self) {
        // `BasicLink::disable` publishes its disabled state before its first
        // await so that cancelling the future cannot leave Link reporting
        // enabled with only part of the pipeline stopped. Audio teardown has
        // to sit on the same side of that await for the same reason: dropping
        // this future while it is pending would otherwise leave the peer-sync
        // task running and this peer's audio endpoint announced against a
        // disabled session. The request is preserved, so a later
        // `LinkAudio::enable` resumes sharing.
        self.stop_audio_sharing();
        self.link.disable().await;
    }

    /// Forwards to [`BasicLink::enable_start_stop_sync`].
    pub fn enable_start_stop_sync(&mut self, enable: bool) {
        self.link.enable_start_stop_sync(enable);
    }

    /// Forwards to [`BasicLink::enable_arrangement_sync`].
    pub fn enable_arrangement_sync(&mut self, enable: bool) {
        self.link.enable_arrangement_sync(enable);
    }

    /// Forwards to [`BasicLink::set_num_peers_callback`].
    pub fn set_num_peers_callback<F>(&mut self, callback: F)
    where
        F: Fn(usize) + Send + 'static,
    {
        self.link.set_num_peers_callback(callback);
    }

    /// Forwards to [`BasicLink::set_tempo_callback`].
    pub fn set_tempo_callback<F>(&mut self, callback: F)
    where
        F: Fn(f64) + Send + 'static,
    {
        self.link.set_tempo_callback(callback);
    }

    /// Forwards to [`BasicLink::set_start_stop_callback`].
    pub fn set_start_stop_callback<F>(&mut self, callback: F)
    where
        F: Fn(bool) + Send + 'static,
    {
        self.link.set_start_stop_callback(callback);
    }

    /// Forwards to [`BasicLink::set_audio_endpoint_callback`].
    pub fn set_audio_endpoint_callback<F>(&mut self, callback: F)
    where
        F: Fn(crate::link::node::NodeId, Option<SocketAddrV4>) + Send + 'static,
    {
        self.link.set_audio_endpoint_callback(callback);
    }

    /// Forwards to [`BasicLink::commit_app_session_state`].
    /// Its non-RT synchronous mutex waits may block this async task.
    pub async fn commit_app_session_state(
        &mut self,
        state: SessionState,
    ) -> Result<(), crate::link::CommitError> {
        self.link.commit_app_session_state(state).await
    }

    /// Forwards the at-most-one-request, non-RT audio commit drain.
    /// Synchronous mutex waits may block this async task; see
    /// [`BasicLink::process_audio_session_state_updates`].
    pub async fn process_audio_session_state_updates(
        &self,
    ) -> Option<(
        crate::link::AudioCommitTicket,
        Result<(), crate::link::CommitError>,
    )> {
        self.link.process_audio_session_state_updates().await
    }

    /// The local peer name used for identification in the session.
    pub fn peer_name(&self) -> String {
        self.engine.peer_name()
    }

    /// Changes the local peer name. Names longer than 256 bytes are truncated.
    pub fn set_peer_name(&self, name: impl Into<String>) {
        self.engine.set_peer_name(name);
    }

    /// Registers a callback invoked when channels are discovered, disappear,
    /// or are renamed. The callback is invoked on a Link-managed thread.
    pub fn set_channels_changed_callback<F>(&self, callback: F)
    where
        F: Fn() + Send + 'static,
    {
        let callback: ChannelsChangedCallback = Box::new(callback);
        self.engine.set_channels_changed_callback(callback);
    }

    /// The audio channels currently available in the session.
    pub fn channels(&self) -> Vec<Channel> {
        self.engine.channels()
    }

    /// Publishes a new audio channel to the session.
    ///
    /// `max_num_samples` should account for the number of channels times the
    /// number of frames written in one audio callback.
    pub fn add_sink(&self, name: impl Into<String>, max_num_samples: usize) -> LinkAudioSink {
        LinkAudioSink {
            sink: self.engine.add_sink(name, max_num_samples),
            engine: self.engine.clone(),
        }
    }

    /// Subscribes to a channel published by another peer. The callback is
    /// invoked on a Link-managed thread whenever a buffer arrives.
    pub fn add_source<F>(&self, id: Id, callback: F) -> LinkAudioSource
    where
        F: FnMut(SourceBufferHandle<'_>) + Send + 'static,
    {
        let mut callback = callback;
        LinkAudioSource {
            source: self.engine.add_source(
                id,
                Box::new(move |handle| {
                    callback(SourceBufferHandle {
                        samples: handle.samples,
                        info: handle.info,
                    })
                }),
            ),
            engine: self.engine.clone(),
        }
    }

    /// The endpoint LinkAudio traffic is received on.
    pub fn audio_endpoint(&self) -> SocketAddrV4 {
        self.engine.endpoint()
    }

    fn spawn_peer_sync(&self, epoch: u64) -> tokio::task::JoinHandle<()> {
        let engine = self.engine.clone();
        let peers = self.link.controller().peers();
        let controller_peer_state = self.link.controller().peer_state.clone();

        self.link.controller().spawn_on_io(async move {
            let mut interval = tokio::time::interval(PEER_SYNC_PERIOD);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

            loop {
                interval.tick().await;

                // `abort()` cannot interrupt the body below — its only await is
                // the tick — so teardown is observed here and, authoritatively,
                // by the epoch the engine checks under its own state lock.
                if engine.sync_epoch() != epoch {
                    return;
                }

                if let Ok(peer_state) = controller_peer_state.try_lock() {
                    engine.set_identity_at(epoch, peer_state.ident(), peer_state.session_id());
                }

                let discovered: Vec<(crate::link::node::NodeId, Option<SocketAddrV4>)> =
                    match peers.try_lock() {
                        Ok(peers) => peers
                            .iter()
                            .map(|peer| (peer.peer_state.ident(), peer.peer_state.audio_endpoint))
                            .collect(),
                        Err(_) => continue,
                    };

                for (peer_id, endpoint) in &discovered {
                    engine.saw_link_audio_endpoint_at(epoch, *peer_id, *endpoint);
                }

                let peer_ids: Vec<crate::link::node::NodeId> =
                    discovered.iter().map(|(id, _)| *id).collect();
                engine.update_session_peers_at(epoch, &peer_ids);
            }
        })
    }
}

impl Deref for LinkAudio {
    type Target = BasicLink;

    fn deref(&self) -> &Self::Target {
        &self.link
    }
}

impl Drop for LinkAudio {
    fn drop(&mut self) {
        // Ported from upstream's shutdown-ordering fix (SessionController):
        // audio must be torn down — endpoint withdrawn, channel byes sent,
        // peers cleared, sync task stopped — before `link` (our `BasicLink`/
        // `Controller`) is dropped and its own discovery/session teardown
        // begins. Struct field order alone doesn't guarantee this, since
        // `link` is declared before `engine`, so we do it explicitly here.
        match self.link.controller().peer_state.try_lock() {
            Ok(mut state) => state.audio_endpoint = None,
            Err(std::sync::TryLockError::Poisoned(error)) => {
                error.into_inner().audio_endpoint = None;
            }
            Err(std::sync::TryLockError::WouldBlock) => {
                tracing::debug!("final audio endpoint withdrawal skipped: peer state is locked");
            }
        }
        if let Some(task) = self.sync_task.take() {
            task.abort();
        }
        // Close audio before core shutdown. Its tasks share the core executor:
        // the following field drop joins both, even if an audio callback was
        // already running or a source/sink retains the engine.
        self.engine.shutdown();
    }
}

/// A channel published to the Link session.
///
/// The channel is visible to other peers for the lifetime of the sink. Audio
/// is only sent while at least one peer has a matching source.
pub struct LinkAudioSink {
    sink: Arc<Sink>,
    engine: Arc<AudioEngine>,
}

impl LinkAudioSink {
    /// The channel identifier, which peers use to subscribe.
    pub fn id(&self) -> Id {
        self.sink.id()
    }

    pub fn name(&self) -> String {
        self.sink.name()
    }

    /// Renames the channel. Names longer than 256 bytes are truncated.
    pub fn set_name(&self, name: impl Into<String>) {
        self.sink.set_name(name);
    }

    /// Requests a larger buffer size for future buffers. Shrinking is a no-op.
    pub fn request_max_num_samples(&self, num_samples: usize) {
        self.sink.request_max_num_samples(num_samples);
    }

    pub fn max_num_samples(&self) -> usize {
        self.sink.max_num_samples()
    }

    /// Is any peer currently receiving this channel?
    pub fn is_connected(&self) -> bool {
        self.sink.is_connected()
    }

    /// Retains a buffer for writing. Returns `None` if no peer is listening or
    /// no buffer is available. Realtime-safe.
    pub fn buffer(&self) -> Option<SinkBufferHandle<'_>> {
        self.sink.retain_buffer()
    }
}

impl Drop for LinkAudioSink {
    fn drop(&mut self) {
        self.engine.remove_sink(self.sink.id());
    }
}

/// A subscription to a channel published by another peer.
pub struct LinkAudioSource {
    source: Arc<Source>,
    engine: Arc<AudioEngine>,
}

impl LinkAudioSource {
    /// The identifier of the channel being received.
    pub fn id(&self) -> Id {
        self.source.id()
    }
}

impl Drop for LinkAudioSource {
    fn drop(&mut self) {
        self.engine.remove_source(self.source.id());
    }
}

/// A block of received audio and the information needed to place it on the
/// local beat grid.
#[derive(Debug)]
pub struct SourceBufferHandle<'a> {
    /// The received samples, interleaved by channel.
    pub samples: &'a [i16],
    pub info: BufferInfo,
}

impl SourceBufferHandle<'_> {
    /// The local beat time at the beginning of the buffer, or `None` if the
    /// buffer originates from a different Link session.
    pub fn begin_beats(&self, session_state: &SessionState, quantum: f64) -> Option<f64> {
        begin_beats(&self.info, session_state, quantum)
    }

    /// The local beat time at the end of the buffer, or `None` if the buffer
    /// originates from a different Link session.
    pub fn end_beats(&self, session_state: &SessionState, quantum: f64) -> Option<f64> {
        end_beats(&self.info, session_state, quantum)
    }
}

impl BufferInfo {
    /// The local beat time at the beginning of the buffer.
    pub fn begin_beats(&self, session_state: &SessionState, quantum: f64) -> Option<f64> {
        begin_beats(self, session_state, quantum)
    }

    /// The local beat time at the end of the buffer.
    pub fn end_beats(&self, session_state: &SessionState, quantum: f64) -> Option<f64> {
        end_beats(self, session_state, quantum)
    }

    /// Duration of the buffer in beats, derived from its frame count, sample
    /// rate and tempo.
    pub fn duration_in_beats(&self) -> f64 {
        if self.sample_rate == 0 || self.tempo <= 0.0 {
            return 0.0;
        }
        let seconds = self.num_frames as f64 / self.sample_rate as f64;
        seconds * self.tempo / 60.0
    }
}

fn begin_beats(info: &BufferInfo, session_state: &SessionState, quantum: f64) -> Option<f64> {
    (info.session_id == session_state.timeline_session_id().0)
        .then(|| local_beat_at_global_beat(session_state, info.session_beat_time, quantum))
}

fn end_beats(info: &BufferInfo, session_state: &SessionState, quantum: f64) -> Option<f64> {
    if info.session_id != session_state.timeline_session_id().0 {
        return None;
    }
    let duration = info.duration_in_beats();
    if session_state.has_arrangement() {
        Some(local_beat_at_global_beat(
            session_state,
            info.session_beat_time + duration,
            quantum,
        ))
    } else {
        Some(local_beat_at_global_beat(session_state, info.session_beat_time, quantum) + duration)
    }
}

fn local_beat_at_global_beat(state: &SessionState, global: f64, quantum: f64) -> f64 {
    let timeline = state.timeline();
    let q = Beats::new(quantum);
    let phase_beat = beat_at_global_beat(&timeline, Beats::new(global), q);
    if state.has_arrangement() {
        state.beat_at_time(from_phase_encoded_beats(&timeline, phase_beat, q), quantum)
    } else {
        phase_beat.floating()
    }
}

fn session_timeline_beat_at_local_beat(state: &SessionState, local: f64, quantum: f64) -> f64 {
    if state.has_arrangement() {
        let time = state.time_at_beat(local, quantum);
        to_phase_encoded_beats(&state.timeline(), time, Beats::new(quantum)).floating()
    } else {
        local
    }
}

/// Commits a sink buffer using a captured Link session state.
impl SinkBufferHandle<'_> {
    /// Commits the buffer, aligning it to the session beat grid.
    ///
    /// The session state, quantum and beats at buffer begin must be the same
    /// values used to render the audio locally.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_with_session_state(
        self,
        session_state: &SessionState,
        session_id: Id,
        beats_at_buffer_begin: f64,
        quantum: f64,
        num_frames: usize,
        num_channels: usize,
        sample_rate: u32,
    ) -> bool {
        let timeline = session_state.timeline();
        self.commit(
            &timeline,
            session_id,
            session_timeline_beat_at_local_beat(session_state, beats_at_buffer_begin, quantum),
            quantum,
            num_frames,
            num_channels,
            sample_rate,
        )
    }
}

fn local_ipv4() -> std::io::Result<Ipv4Addr> {
    list_afinet_netifas()
        .map_err(|e| std::io::Error::other(format!("failed to enumerate network interfaces: {e}")))?
        .iter()
        .find_map(|(_, ip)| match ip {
            IpAddr::V4(ipv4) if !ip.is_loopback() => Some(*ipv4),
            _ => None,
        })
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::AddrNotAvailable,
                "no non-loopback IPv4 interface found",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::{
        node::NodeId,
        sessions::SessionId,
        state::{ClientStartStopState, ClientState},
        tempo::Tempo,
        timeline::Timeline,
        to_session_state,
    };
    use chrono::Duration;

    const SHUTDOWN_TIMEOUT: StdDuration = StdDuration::from_secs(5);

    fn announcement_peer(link: &LinkAudio) -> (std::net::UdpSocket, Vec<u8>) {
        // These shutdown witnesses inject engine traffic without running discovery.
        link.engine.begin_peer_sync();
        use crate::link_audio::{
            messages::{encode_message, PEER_ANNOUNCEMENT},
            payload::{ChannelAnnouncement, ChannelAnnouncements, Entry},
        };
        let socket = std::net::UdpSocket::bind((*link.audio_endpoint().ip(), 0)).unwrap();
        let std::net::SocketAddr::V4(endpoint) = socket.local_addr().unwrap() else {
            unreachable!()
        };
        let peer = NodeId::new();
        link.engine.saw_link_audio_endpoint(peer, Some(endpoint));
        let payload = ChannelAnnouncements {
            channels: vec![ChannelAnnouncement {
                id: NodeId::new(),
                name: "shutdown witness".into(),
            }],
        }
        .to_payload();
        (
            socket,
            encode_message(peer, 5, PEER_ANNOUNCEMENT, &payload).unwrap(),
        )
    }

    async fn external_audio_drop_joins_real_receive_callback() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc,
        };
        let link = LinkAudio::new(120.0, "join witness").await.unwrap();
        let expected = link
            .controller()
            .spawn_on_io(async { std::thread::current().id() })
            .await
            .unwrap();
        let (peer, packet) = announcement_peer(&link);
        let engine = link.engine.clone();
        let epoch = engine.sync_epoch();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let (started, running) = mpsc::channel();
        let (release, released) = mpsc::channel();
        link.set_channels_changed_callback(move || {
            count.fetch_add(1, Ordering::AcqRel);
            started.send(std::thread::current().id()).unwrap();
            released.recv_timeout(SHUTDOWN_TIMEOUT).unwrap();
        });
        peer.send_to(&packet, link.audio_endpoint()).unwrap();
        // Blocking the caller runtime proves this is real owned-executor work.
        assert_eq!(running.recv_timeout(SHUTDOWN_TIMEOUT).unwrap(), expected);
        let (finished, done) = mpsc::channel();
        let dropper = std::thread::spawn(move || {
            drop(link);
            finished.send(()).unwrap();
        });
        let deadline = std::time::Instant::now() + SHUTDOWN_TIMEOUT;
        while engine.sync_epoch() == epoch {
            assert!(
                std::time::Instant::now() < deadline,
                "audio admission did not close"
            );
            std::thread::yield_now();
        }
        assert!(matches!(done.try_recv(), Err(mpsc::TryRecvError::Empty)));
        release.send(()).unwrap();
        done.recv_timeout(SHUTDOWN_TIMEOUT).unwrap();
        dropper.join().unwrap();
        assert_eq!(calls.load(Ordering::Acquire), 1);
    }

    #[tokio::test]
    async fn audio_drop_joins_receive_callback_with_current_thread_caller() {
        external_audio_drop_joins_real_receive_callback().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn audio_drop_joins_receive_callback_with_multithread_caller() {
        external_audio_drop_joins_real_receive_callback().await;
    }

    #[tokio::test]
    async fn audio_receive_callback_can_drop_link_without_self_join() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc, Mutex,
        };
        let link = LinkAudio::new(120.0, "reentrant witness").await.unwrap();
        let (peer, packet) = announcement_peer(&link);
        let endpoint = link.audio_endpoint();
        let session = Arc::downgrade(&link.controller().session_state);
        let owner = Arc::new(Mutex::new(None::<LinkAudio>));
        let current = owner.clone();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let (finished, done) = mpsc::channel();
        link.set_channels_changed_callback(move || {
            count.fetch_add(1, Ordering::AcqRel);
            drop(current.lock().unwrap().take());
            finished.send(()).unwrap();
        });
        *owner.lock().unwrap() = Some(link);
        peer.send_to(&packet, endpoint).unwrap();
        done.recv_timeout(SHUTDOWN_TIMEOUT).unwrap();
        let deadline = std::time::Instant::now() + SHUTDOWN_TIMEOUT;
        while session.upgrade().is_some() {
            assert!(
                std::time::Instant::now() < deadline,
                "reentrant core cleanup did not finish"
            );
            std::thread::yield_now();
        }
        assert_eq!(calls.load(Ordering::Acquire), 1);
    }

    #[tokio::test]
    async fn audio_drop_completes_peer_sync_cancellation_without_caller_progress() {
        let mut link = LinkAudio::new(120.0, "sync witness").await.unwrap();
        link.enable().await;
        for _ in 0..3 {
            link.enable_link_audio(true);
            link.enable_link_audio(false);
        }
        link.enable_link_audio(true);
        let task = link.sync_task.as_ref().unwrap().abort_handle();
        let engine = Arc::downgrade(&link.engine);
        drop(link);
        assert!(task.is_finished());
        assert!(engine.upgrade().is_none());
    }

    #[tokio::test]
    async fn audio_sharing_does_not_run_while_link_is_disabled() {
        // Ported from upstream's `fcaefc6d3bec` ("Set LinkAudio to disabled
        // when Link is disabled"): requesting audio sharing before Link is
        // enabled must not start it, and disabling Link must stop it even
        // though the application never asked to turn audio off.
        let mut link = LinkAudio::new(120.0, "enablement witness").await.unwrap();

        link.enable_link_audio(true);
        assert!(link.is_link_audio_enabled());
        assert!(link.sync_task.is_none());

        link.enable().await;
        assert!(link.sync_task.is_some());

        link.disable().await;
        assert!(link.is_link_audio_enabled());
        assert!(link.sync_task.is_none());

        link.enable().await;
        assert!(link.sync_task.is_some());
    }

    #[tokio::test]
    async fn disabled_audio_rejects_requests_and_resumes_without_recreating_the_engine() {
        use crate::link_audio::{
            messages::{encode_message, CHANNEL_REQUEST},
            payload::ChannelRequest,
        };

        let mut link = LinkAudio::new(120.0, "paused witness").await.unwrap();
        let sink = link.engine.add_sink("drums", 64);
        let endpoint = link.audio_endpoint();
        let peer = tokio::net::UdpSocket::bind((*endpoint.ip(), 0))
            .await
            .unwrap();
        let peer_id = NodeId::new();
        let packet = encode_message(
            peer_id,
            5,
            CHANNEL_REQUEST,
            &ChannelRequest {
                peer_id,
                channel_id: sink.id(),
            }
            .to_payload(),
        )
        .unwrap();

        let assert_paused = || async {
            for _ in 0..20 {
                peer.send_to(&packet, endpoint).await.unwrap();
                tokio::time::sleep(StdDuration::from_millis(5)).await;
                assert!(
                    !sink.is_connected(),
                    "a late request resumed disabled audio"
                );
            }
        };
        let connect = || async {
            tokio::time::timeout(SHUTDOWN_TIMEOUT, async {
                while !sink.is_connected() {
                    peer.send_to(&packet, endpoint).await.unwrap();
                    tokio::time::sleep(StdDuration::from_millis(5)).await;
                }
            })
            .await
            .expect("audio did not resume");
        };

        assert_paused().await;
        link.enable_link_audio(true);
        assert_paused().await;
        link.enable().await;
        connect().await;
        link.disable().await;
        assert_paused().await;
        link.enable().await;
        connect().await;
        link.enable_link_audio(false);
        assert_paused().await;
        link.enable_link_audio(true);
        connect().await;
    }

    #[tokio::test]
    async fn cancelling_disable_still_stops_audio_sharing() {
        // `BasicLink::disable` publishes its disabled state before its first
        // await so cancellation cannot leave Link half-disabled. Audio
        // teardown has to be on the same side of that await, or a dropped
        // `disable` future leaves the peer-sync task running and this peer's
        // audio endpoint announced against a disabled session.
        use std::{future::Future, task::Poll};

        let mut link = LinkAudio::new(120.0, "cancellation witness").await.unwrap();
        link.enable().await;
        link.enable_link_audio(true);
        assert!(link.sync_task.is_some());

        {
            let mut disabling = Box::pin(link.disable());
            let waker = std::task::Waker::noop();
            let mut cx = std::task::Context::from_waker(waker);
            assert!(matches!(disabling.as_mut().poll(&mut cx), Poll::Pending));
        }

        assert!(link.sync_task.is_none());
        assert!(link.is_link_audio_enabled());
    }

    #[tokio::test]
    async fn drop_does_not_wait_for_a_peer_state_guard_owned_by_the_caller() {
        let link = LinkAudio::new(120.0, "contended drop").await.unwrap();
        let (finished, completion) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let peer_state = link.controller().peer_state.clone();
            let _guard = peer_state.lock().unwrap();
            drop(link);
            finished.send(()).unwrap();
        });
        completion
            .recv_timeout(SHUTDOWN_TIMEOUT)
            .expect("LinkAudio drop blocked behind its caller's peer-state guard");
        worker.join().unwrap();
    }

    #[tokio::test]
    async fn endpoint_is_withdrawn_even_while_peer_state_is_locked() {
        use std::{future::Future, sync::mpsc, task::Context};

        // Withdrawing the endpoint is a state transition, not a reading of
        // one: if the write is dropped because the peer-state lock happened to
        // be held, the peer-sync task stops while peers keep seeing this
        // peer's endpoint announced, and nothing later corrects it — clearing
        // the request afterwards is a no-op, so the next enable re-advertises
        // an endpoint that was supposed to be gone.
        let mut link = LinkAudio::new(120.0, "contention witness").await.unwrap();
        link.enable().await;
        link.enable_link_audio(true);
        assert!(link
            .link
            .controller()
            .peer_state
            .lock()
            .unwrap()
            .audio_endpoint
            .is_some());

        let peer_state = link.link.controller().peer_state.clone();
        let guard = peer_state.lock().unwrap();
        let runtime = tokio::runtime::Handle::current();
        std::thread::scope(|scope| {
            let (started, starting) = mpsc::channel();
            let (polled, polling) = mpsc::channel();
            let link = &mut link;
            let disabler = scope.spawn(move || {
                let _runtime = runtime.enter();
                let mut disabling = Box::pin(link.disable());
                let mut cx = Context::from_waker(std::task::Waker::noop());
                started.send(()).unwrap();
                let _ = disabling.as_mut().poll(&mut cx);
                polled.send(()).unwrap();
            });

            let start = starting.recv_timeout(SHUTDOWN_TIMEOUT);
            let first_poll = polling.recv_timeout(SHUTDOWN_TIMEOUT);
            // Release before asserting or joining so a failure cannot deadlock the worker.
            drop(guard);
            disabler.join().unwrap();
            start.unwrap();
            assert!(
                matches!(first_poll, Err(mpsc::RecvTimeoutError::Timeout)),
                "disable polled past endpoint withdrawal while peer_state was locked"
            );
        });

        assert!(link
            .link
            .controller()
            .peer_state
            .lock()
            .unwrap()
            .audio_endpoint
            .is_none());
        assert!(link.sync_task.is_none());
    }

    #[tokio::test]
    async fn final_channel_disappearance_is_delivered_after_a_running_callback() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc,
        };
        let link = LinkAudio::new(120.0, "notification witness").await.unwrap();
        let (peer, packet) = announcement_peer(&link);
        let engine = Arc::downgrade(&link.engine);
        let calls = AtomicUsize::new(0);
        let (observed, notifications) = mpsc::channel();
        let (release, released) = mpsc::channel();
        link.set_channels_changed_callback(move || {
            observed
                .send(engine.upgrade().unwrap().channels().len())
                .unwrap();
            if calls.fetch_add(1, Ordering::AcqRel) == 0 {
                released.recv_timeout(SHUTDOWN_TIMEOUT).unwrap();
            }
        });
        peer.send_to(&packet, link.audio_endpoint()).unwrap();
        assert_eq!(notifications.recv_timeout(SHUTDOWN_TIMEOUT).unwrap(), 1);
        link.engine.end_peer_sync();
        assert!(link.channels().is_empty());
        release.send(()).unwrap();
        assert_eq!(notifications.recv_timeout(SHUTDOWN_TIMEOUT).unwrap(), 0);
    }

    fn session_state() -> SessionState {
        to_session_state(
            &ClientState {
                timeline: Timeline {
                    tempo: Tempo::new(120.0),
                    beat_origin: Beats::new(0.0),
                    time_origin: Duration::zero(),
                },
                timeline_session_id: SessionId::default(),
                start_stop_state: ClientStartStopState {
                    is_playing: false,
                    time: Duration::zero(),
                    timestamp: Duration::zero(),
                },
                arrangement_timeline: None,
            },
            false,
        )
    }

    fn info() -> BufferInfo {
        BufferInfo {
            num_channels: 2,
            num_frames: 22050,
            sample_rate: 44100,
            count: 1,
            session_beat_time: 4.0,
            tempo: 120.0,
            session_id: NodeId::default(),
        }
    }

    #[test]
    fn buffer_duration_is_derived_from_tempo_and_sample_rate() {
        // Half a second at 120 bpm is one beat.
        assert!((info().duration_in_beats() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn zero_sample_rate_has_no_duration() {
        let info = BufferInfo {
            sample_rate: 0,
            ..info()
        };
        assert_eq!(info.duration_in_beats(), 0.0);
    }

    #[test]
    fn end_beats_follow_begin_beats() {
        let state = session_state();
        let info = info();
        let begin = info.begin_beats(&state, 4.0).unwrap();
        let end = info.end_beats(&state, 4.0).unwrap();
        assert!((end - begin - 1.0).abs() < 1e-9);
    }

    #[test]
    fn beat_mapping_roundtrips_through_the_session_state() {
        let state = session_state();
        let timeline = state.timeline();
        let local = crate::link_audio::beat_time_mapping::global_beat_at_beat(
            &timeline,
            Beats::new(4.0),
            Beats::new(4.0),
        );
        let info = BufferInfo {
            session_beat_time: local.floating(),
            ..info()
        };
        assert!((info.begin_beats(&state, 4.0).unwrap() - 4.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn arrangement_audio_sink_and_source_use_the_shared_wire_grid() {
        let mut link = LinkAudio::new(120.0, "test").await.unwrap();
        link.enable_arrangement_sync(true);
        assert!(link.is_arrangement_sync_enabled());
        let mut state = link.capture_app_session_state();
        let quantum = 4.0;
        let time = state.time_at_beat(4.0, quantum);
        let session = state.timeline_session_id().0;
        state.set_is_playing(true, time);
        state.set_arrangement_beat_at_time(-11.25, time);

        let (sink, mut reader) = Sink::new("sink", 2, Id::default());
        sink.set_is_connected(true);
        assert!(sink
            .retain_buffer()
            .unwrap()
            .commit_with_session_state(&state, session, -11.25, quantum, 1, 2, 2,));
        assert!(reader.retain_slot());
        let buffer = reader.slot_mut().unwrap();
        assert_eq!(buffer.begin_beats, Beats::new(4.0));
        let mut received = BufferInfo {
            session_beat_time: buffer.begin_beats.floating(),
            session_id: buffer.session_id,
            ..info()
        };
        assert_eq!(received.begin_beats(&state, quantum), Some(-11.25));
        assert_eq!(received.end_beats(&state, quantum), Some(-10.25));
        received.session_id = NodeId([0; 8]);
        assert_eq!(received.begin_beats(&state, quantum), None);
        assert_eq!(received.end_beats(&state, quantum), None);
    }
}
