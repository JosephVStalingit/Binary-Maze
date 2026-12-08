use futures_util::{Sink, SinkExt, StreamExt};
use serde_json::{json, Value};
use std::fmt::Display;
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::thread;
use tokio::sync::mpsc;
use tokio::time::{self, Duration};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::SEC_WEBSOCKET_PROTOCOL;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use webrtc::api::APIBuilder;
use webrtc::data_channel::data_channel_message::DataChannelMessage;
use webrtc::data_channel::RTCDataChannel;
use webrtc::ice_transport::ice_candidate::RTCIceCandidateInit;
use webrtc::ice_transport::ice_credential_type::RTCIceCredentialType;
use webrtc::ice_transport::ice_server::RTCIceServer;
use webrtc::peer_connection::configuration::RTCConfiguration;
use webrtc::peer_connection::peer_connection_state::RTCPeerConnectionState;
use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
use webrtc::peer_connection::RTCPeerConnection;

const DATA_CHANNEL_LABEL: &str = "binary-maze-v1";
const DEFAULT_STUN_SERVER: &str = "stun:stun.l.google.com:19302";
const MAX_MQTT_PACKET_SIZE: usize = 1_048_576;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PvpRole {
    Host,
    Guest,
}

impl PvpRole {
    fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Guest => "guest",
        }
    }
}

pub struct PvpConfig {
    pub role: PvpRole,
    pub token: String,
    pub seed: String,
    pub broker_url: String,
    pub turn_url: String,
    pub turn_username: String,
    pub turn_credential: String,
}

pub enum NetEvent {
    Status(String),
    Started(String),
    PeerMessage(Value),
    Disconnected,
}

enum NetCommand {
    Send(String),
    Stop,
}

pub struct PvpSession {
    commands: mpsc::UnboundedSender<NetCommand>,
    events: std_mpsc::Receiver<NetEvent>,
}

impl PvpSession {
    pub fn start(config: PvpConfig) -> Result<Self, String> {
        validate_config(&config)?;
        let client_id = format!("bm-{}", random_hex(12)?);
        let (command_tx, command_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = std_mpsc::channel();
        thread::Builder::new()
            .name("binary-maze-pvp".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = event_tx.send(NetEvent::Status(format!(
                            "Unable to start networking runtime: {error}"
                        )));
                        let _ = event_tx.send(NetEvent::Disconnected);
                        return;
                    }
                };
                if let Err(error) =
                    runtime.block_on(run_session(config, client_id, command_rx, event_tx.clone()))
                {
                    let _ = event_tx.send(NetEvent::Status(error));
                    let _ = event_tx.send(NetEvent::Disconnected);
                }
            })
            .map_err(|error| format!("Unable to start networking thread: {error}"))?;

        Ok(Self {
            commands: command_tx,
            events: event_rx,
        })
    }

    pub fn send(&self, message: &Value) -> Result<(), String> {
        let payload = serde_json::to_string(message)
            .map_err(|error| format!("Unable to encode player data: {error}"))?;
        self.commands
            .send(NetCommand::Send(payload))
            .map_err(|_| "The networking thread has stopped.".to_owned())
    }

    pub fn poll(&self) -> Vec<NetEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            events.push(event);
        }
        events
    }
}

impl Drop for PvpSession {
    fn drop(&mut self) {
        let _ = self.commands.send(NetCommand::Stop);
    }
}

fn validate_config(config: &PvpConfig) -> Result<(), String> {
    if !is_valid_token(&config.token) {
        return Err("Room token must contain exactly 64 hexadecimal characters.".to_owned());
    }
    if !config.broker_url.starts_with("wss://") {
        return Err("The MQTT broker URL must use secure wss://.".to_owned());
    }
    if config.role == PvpRole::Host && config.seed.trim().is_empty() {
        return Err("Enter a maze seed before creating a match.".to_owned());
    }
    if config.seed.chars().count() > 32 {
        return Err("Maze seeds are limited to 32 characters.".to_owned());
    }
    if config.turn_url.is_empty() {
        if !config.turn_username.is_empty() || !config.turn_credential.is_empty() {
            return Err("Enter a TURN URL as well as its username and credential.".to_owned());
        }
    } else {
        if !config.turn_url.starts_with("turn:") && !config.turn_url.starts_with("turns:") {
            return Err("TURN URL must use the turn: or turns: scheme.".to_owned());
        }
        if config.turn_username.is_empty() || config.turn_credential.is_empty() {
            return Err("TURN requires both a username and credential.".to_owned());
        }
    }
    Ok(())
}

pub fn is_valid_token(token: &str) -> bool {
    token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn generate_room_token() -> Result<String, String> {
    random_hex(32)
}

fn random_hex(length: usize) -> Result<String, String> {
    let mut bytes = vec![0; length];
    getrandom::getrandom(&mut bytes)
        .map_err(|error| format!("Secure random number generation failed: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

async fn run_session(
    config: PvpConfig,
    client_id: String,
    mut commands: mpsc::UnboundedReceiver<NetCommand>,
    events: std_mpsc::Sender<NetEvent>,
) -> Result<(), String> {
    let topic = format!("binary-maze/v1/{}", config.token);
    let _ = events.send(NetEvent::Status("Connecting to MQTT broker…".to_owned()));

    let mut request = config
        .broker_url
        .as_str()
        .into_client_request()
        .map_err(|error| format!("Invalid MQTT broker URL: {error}"))?;
    request
        .headers_mut()
        .insert(SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static("mqtt"));
    let (socket, _) = time::timeout(Duration::from_secs(15), connect_async(request))
        .await
        .map_err(|_| "Timed out connecting to the MQTT broker.".to_owned())?
        .map_err(|error| format!("MQTT connection failed: {error}"))?;
    let (mut sink, mut stream) = socket.split();
    sink.send(Message::Binary(mqtt_connect_packet(&client_id)))
        .await
        .map_err(|error| format!("MQTT connection request failed: {error}"))?;

    let mut decoder = MqttDecoder::default();
    let mut connected = false;
    while !connected {
        let message = time::timeout(Duration::from_secs(15), stream.next())
            .await
            .map_err(|_| "Timed out waiting for the MQTT broker.".to_owned())?
            .ok_or_else(|| "MQTT broker closed the connection.".to_owned())?
            .map_err(|error| format!("MQTT connection failed: {error}"))?;
        if let Message::Binary(payload) = message {
            for packet in decoder.push(&payload)? {
                if packet.packet_type == 2 {
                    if packet.body.len() < 2 || packet.body[1] != 0 {
                        return Err("MQTT broker rejected the connection.".to_owned());
                    }
                    connected = true;
                }
            }
        } else if matches!(message, Message::Close(_)) {
            return Err("MQTT broker closed the connection.".to_owned());
        }
    }

    sink.send(Message::Binary(mqtt_subscribe_packet(&topic)))
        .await
        .map_err(|error| format!("Unable to subscribe to the room: {error}"))?;
    let mut subscribed = false;
    while !subscribed {
        let message = time::timeout(Duration::from_secs(15), stream.next())
            .await
            .map_err(|_| "Timed out waiting for room subscription.".to_owned())?
            .ok_or_else(|| "MQTT broker closed the connection.".to_owned())?
            .map_err(|error| format!("MQTT subscription failed: {error}"))?;
        match message {
            Message::Binary(payload) => {
                for packet in decoder.push(&payload)? {
                    if packet.packet_type == 9 {
                        if packet.body.len() < 3 || packet.body[2] == 0x80 {
                            return Err("MQTT broker rejected the room subscription.".to_owned());
                        }
                        subscribed = true;
                    }
                }
            }
            Message::Ping(payload) => {
                sink.send(Message::Pong(payload))
                    .await
                    .map_err(|error| format!("MQTT heartbeat failed: {error}"))?;
            }
            Message::Close(_) => return Err("MQTT broker closed the connection.".to_owned()),
            _ => {}
        }
    }
    if config.role == PvpRole::Guest {
        send_signal(
            &mut sink,
            &topic,
            &client_id,
            config.role,
            "join",
            json!({}),
        )
        .await?;
    }

    let mut ice_servers = vec![RTCIceServer {
        urls: vec![DEFAULT_STUN_SERVER.to_owned()],
        username: String::new(),
        credential: String::new(),
        credential_type: RTCIceCredentialType::Password,
    }];
    if !config.turn_url.is_empty() {
        ice_servers.push(RTCIceServer {
            urls: vec![config.turn_url.clone()],
            username: config.turn_username.clone(),
            credential: config.turn_credential.clone(),
            credential_type: RTCIceCredentialType::Password,
        });
    }
    let api = APIBuilder::new().build();
    let peer = Arc::new(
        api.new_peer_connection(RTCConfiguration {
            ice_servers,
            ..Default::default()
        })
        .await
        .map_err(|error| format!("Unable to create WebRTC connection: {error}"))?,
    );
    let channel_slot = Arc::new(Mutex::new(None));
    let remote_id = Arc::new(Mutex::new(None::<String>));
    let pending_candidates = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));

    install_peer_state_handler(&peer, events.clone());
    if config.role == PvpRole::Host {
        let channel = peer
            .create_data_channel(DATA_CHANNEL_LABEL, None)
            .await
            .map_err(|error| format!("Unable to create game channel: {error}"))?;
        configure_channel(
            channel,
            config.role,
            config.seed.clone(),
            channel_slot.clone(),
            events.clone(),
        );
    } else {
        let role = config.role;
        let seed = config.seed.clone();
        let slot = channel_slot.clone();
        let events_for_channel = events.clone();
        peer.on_data_channel(Box::new(move |channel| {
            configure_channel(
                channel,
                role,
                seed.clone(),
                slot.clone(),
                events_for_channel.clone(),
            );
            Box::pin(async {})
        }));
    }

    let local_offer = if config.role == PvpRole::Host {
        let mut gathered = peer.gathering_complete_promise().await;
        let offer = peer
            .create_offer(None)
            .await
            .map_err(|error| format!("Unable to create WebRTC offer: {error}"))?;
        peer.set_local_description(offer)
            .await
            .map_err(|error| format!("Unable to start ICE gathering: {error}"))?;
        let _ = gathered.recv().await;
        peer.local_description().await
    } else {
        None
    };

    let _ = events.send(NetEvent::Status(if config.role == PvpRole::Host {
        "Room ready. Share the 64-character token with your opponent.".to_owned()
    } else {
        "Room joined. Waiting for the host…".to_owned()
    }));

    let mut ping_timer = time::interval_at(
        time::Instant::now() + Duration::from_secs(20),
        Duration::from_secs(20),
    );
    let mut connected_peer = None::<String>;
    loop {
        tokio::select! {
            incoming = stream.next() => {
                let message = incoming
                    .ok_or_else(|| "MQTT broker closed the connection.".to_owned())?
                    .map_err(|error| format!("MQTT connection failed: {error}"))?;
                match message {
                    Message::Binary(payload) => {
                        for packet in decoder.push(&payload)? {
                            if packet.packet_type == 3 {
                                let Some((received_topic, payload)) = parse_mqtt_publish(&packet.body) else {
                                    let _ = events.send(NetEvent::Status(
                                        "Ignored malformed MQTT publish packet.".to_owned()
                                    ));
                                    continue;
                                };
                                if received_topic != topic {
                                    continue;
                                }
                                let signal: Value = match serde_json::from_slice(payload) {
                                    Ok(signal) => signal,
                                    Err(error) => {
                                        let _ = events.send(NetEvent::Status(format!(
                                            "Ignored invalid room signal: {error}"
                                        )));
                                        continue;
                                    }
                                };
                                let from = signal.get("from").and_then(Value::as_str).unwrap_or_default();
                                if from.is_empty() || from == client_id {
                                    continue;
                                }
                                let kind = signal.get("kind").and_then(Value::as_str).unwrap_or_default();
                                let data = signal.get("data").cloned().unwrap_or(Value::Null);

                                if kind == "join" && config.role == PvpRole::Host {
                                    let mut remote = remote_id.lock().expect("remote ID mutex poisoned");
                                    if remote.as_deref().map_or(false, |existing| existing != from) {
                                        continue;
                                    }
                                    *remote = Some(from.to_owned());
                                    connected_peer = Some(from.to_owned());
                                    if let Some(offer) = &local_offer {
                                        send_signal(&mut sink, &topic, &client_id, config.role, "offer", json!(offer)).await?;
                                    }
                                } else {
                                    if let Some(remote) = connected_peer.as_deref() {
                                        if remote != from {
                                            continue;
                                        }
                                    }
                                    match kind {
                                        "offer" if config.role == PvpRole::Guest => {
                                            if connected_peer.as_deref().map_or(false, |peer| peer != from) {
                                                continue;
                                            }
                                            if peer.remote_description().await.is_some() {
                                                continue;
                                            }
                                            connected_peer = Some(from.to_owned());
                                            *remote_id.lock().expect("remote ID mutex poisoned") = Some(from.to_owned());
                                            let offer: RTCSessionDescription = serde_json::from_value(data)
                                                .map_err(|error| format!("Invalid WebRTC offer: {error}"))?;
                                            peer.set_remote_description(offer)
                                                .await
                                                .map_err(|error| format!("Unable to accept WebRTC offer: {error}"))?;
                                            add_pending_candidates(&peer, &pending_candidates, from).await?;
                                            let mut gathered = peer.gathering_complete_promise().await;
                                            let answer = peer.create_answer(None).await
                                                .map_err(|error| format!("Unable to create WebRTC answer: {error}"))?;
                                            peer.set_local_description(answer).await
                                                .map_err(|error| format!("Unable to gather ICE candidates: {error}"))?;
                                            let _ = gathered.recv().await;
                                            if let Some(answer) = peer.local_description().await {
                                                send_signal(&mut sink, &topic, &client_id, config.role, "answer", json!(answer)).await?;
                                            }
                                            let _ = events.send(NetEvent::Status("Exchanging ICE candidates…".to_owned()));
                                        }
                                        "answer" if config.role == PvpRole::Host => {
                                            if peer.remote_description().await.is_none() {
                                                let answer: RTCSessionDescription = serde_json::from_value(data)
                                                    .map_err(|error| format!("Invalid WebRTC answer: {error}"))?;
                                                peer.set_remote_description(answer).await
                                                    .map_err(|error| format!("Unable to accept WebRTC answer: {error}"))?;
                                                add_pending_candidates(&peer, &pending_candidates, from).await?;
                                                let _ = events.send(NetEvent::Status("Exchanging ICE candidates…".to_owned()));
                                            }
                                        }
                                        "candidate" => {
                                            if connected_peer.as_deref().map_or(false, |peer| peer != from) {
                                                continue;
                                            }
                                            if connected_peer.is_none() {
                                                pending_candidates.lock().expect("candidate mutex poisoned")
                                                    .push((from.to_owned(), data));
                                            } else if peer.remote_description().await.is_some() {
                                                let candidate: RTCIceCandidateInit = serde_json::from_value(data)
                                                    .map_err(|error| format!("Invalid ICE candidate: {error}"))?;
                                                peer.add_ice_candidate(candidate).await
                                                    .map_err(|error| format!("Unable to add ICE candidate: {error}"))?;
                                            } else {
                                                pending_candidates.lock().expect("candidate mutex poisoned")
                                                    .push((from.to_owned(), data));
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    Message::Ping(payload) => {
                        sink.send(Message::Pong(payload)).await
                            .map_err(|error| format!("MQTT heartbeat failed: {error}"))?;
                    }
                    Message::Close(_) => return Err("MQTT broker closed the connection.".to_owned()),
                    _ => {}
                }
            }
            command = commands.recv() => {
                match command {
                    Some(NetCommand::Send(payload)) => {
                        let channel = channel_slot.lock().expect("data channel mutex poisoned").clone();
                        match channel {
                            Some(channel) => {
                                channel.send_text(payload).await
                                    .map_err(|error| format!("Unable to send player data: {error}"))?;
                            }
                            None => {
                                let _ = events.send(NetEvent::Status(
                                    "Player data cannot be sent before the peer is connected.".to_owned()
                                ));
                            }
                        }
                    }
                    Some(NetCommand::Stop) | None => break,
                }
            }
            _ = ping_timer.tick() => {
                sink.send(Message::Binary(vec![0xc0, 0]))
                    .await
                    .map_err(|error| format!("MQTT heartbeat failed: {error}"))?;
            }
        }
    }

    let _ = events.send(NetEvent::Disconnected);
    let _ = sink.send(Message::Binary(vec![0xe0, 0])).await;
    let _ = peer.close().await;
    Ok(())
}

async fn add_pending_candidates(
    peer: &RTCPeerConnection,
    pending: &Arc<Mutex<Vec<(String, Value)>>>,
    remote_id: &str,
) -> Result<(), String> {
    let candidates = {
        let mut pending = pending.lock().expect("candidate mutex poisoned");
        let mut selected = Vec::new();
        pending.retain(|(from, candidate)| {
            if from == remote_id {
                selected.push(candidate.clone());
                false
            } else {
                true
            }
        });
        selected
    };
    for candidate in candidates {
        let candidate: RTCIceCandidateInit = serde_json::from_value(candidate)
            .map_err(|error| format!("Invalid ICE candidate: {error}"))?;
        peer.add_ice_candidate(candidate)
            .await
            .map_err(|error| format!("Unable to add ICE candidate: {error}"))?;
    }
    Ok(())
}

fn install_peer_state_handler(peer: &RTCPeerConnection, events: std_mpsc::Sender<NetEvent>) {
    peer.on_peer_connection_state_change(Box::new(move |state: RTCPeerConnectionState| {
        let events = events.clone();
        Box::pin(async move {
            if state == RTCPeerConnectionState::Failed {
                let _ = events.send(NetEvent::Status(
                    "WebRTC connection failed. Check the network or configure a TURN server."
                        .to_owned(),
                ));
            }
        })
    }));
}

fn configure_channel(
    channel: Arc<RTCDataChannel>,
    role: PvpRole,
    seed: String,
    slot: Arc<Mutex<Option<Arc<RTCDataChannel>>>>,
    events: std_mpsc::Sender<NetEvent>,
) {
    *slot.lock().expect("data channel mutex poisoned") = Some(channel.clone());

    let opened_channel = channel.clone();
    let opened_events = events.clone();
    channel.on_open(Box::new(move || {
        let channel = opened_channel.clone();
        let events = opened_events.clone();
        let seed = seed.clone();
        Box::pin(async move {
            if role == PvpRole::Host {
                let start = json!({ "type": "start", "seed": seed }).to_string();
                if let Err(error) = channel.send_text(start).await {
                    let _ = events.send(NetEvent::Status(format!(
                        "Unable to send the shared maze seed: {error}"
                    )));
                    return;
                }
                let _ = events.send(NetEvent::Started(seed));
            } else {
                let _ = events.send(NetEvent::Status(
                    "Peer connected. Waiting for the shared maze seed…".to_owned(),
                ));
            }
        })
    }));

    let message_events = events.clone();
    channel.on_message(Box::new(move |message: DataChannelMessage| {
        let events = message_events.clone();
        Box::pin(async move {
            let Ok(value) = serde_json::from_slice::<Value>(&message.data) else {
                let _ = events.send(NetEvent::Status(
                    "Ignored invalid data received from the peer.".to_owned(),
                ));
                return;
            };
            if role == PvpRole::Guest && value.get("type").and_then(Value::as_str) == Some("start")
            {
                let seed = value
                    .get("seed")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if seed.trim().is_empty() || seed.chars().count() > 32 {
                    let _ = events.send(NetEvent::Status(
                        "Host sent an invalid maze seed.".to_owned(),
                    ));
                    return;
                }
                let _ = events.send(NetEvent::Started(seed.to_owned()));
            } else {
                let _ = events.send(NetEvent::PeerMessage(value));
            }
        })
    }));

    let closed_events = events;
    channel.on_close(Box::new(move || {
        let events = closed_events.clone();
        Box::pin(async move {
            let _ = events.send(NetEvent::Status("Peer disconnected.".to_owned()));
            let _ = events.send(NetEvent::Disconnected);
        })
    }));
}

async fn send_signal<S>(
    sink: &mut S,
    topic: &str,
    client_id: &str,
    role: PvpRole,
    kind: &str,
    data: Value,
) -> Result<(), String>
where
    S: Sink<Message> + Unpin,
    S::Error: Display,
{
    let signal = json!({
        "from": client_id,
        "role": role.as_str(),
        "kind": kind,
        "data": data,
    });
    let payload = serde_json::to_vec(&signal)
        .map_err(|error| format!("Unable to encode room signal: {error}"))?;
    sink.send(Message::Binary(mqtt_publish_packet(topic, &payload)))
        .await
        .map_err(|error| format!("Unable to publish room signal: {error}"))
}

#[derive(Default)]
struct MqttDecoder {
    buffer: Vec<u8>,
}

struct MqttPacket {
    packet_type: u8,
    body: Vec<u8>,
}

impl MqttDecoder {
    fn push(&mut self, incoming: &[u8]) -> Result<Vec<MqttPacket>, String> {
        self.buffer.extend_from_slice(incoming);
        let mut packets = Vec::new();
        let mut cursor = 0;
        loop {
            if self.buffer.len().saturating_sub(cursor) < 2 {
                break;
            }
            let header = self.buffer[cursor];
            let mut multiplier = 1_usize;
            let mut remaining = 0_usize;
            let mut length_bytes = 0;
            let mut complete_length = false;
            while length_bytes < 4 {
                let index = cursor + 1 + length_bytes;
                if index >= self.buffer.len() {
                    break;
                }
                let byte = self.buffer[index];
                remaining = remaining
                    .checked_add(((byte & 0x7f) as usize).saturating_mul(multiplier))
                    .ok_or_else(|| "Invalid MQTT packet length.".to_owned())?;
                length_bytes += 1;
                if byte & 0x80 == 0 {
                    complete_length = true;
                    break;
                }
                multiplier = multiplier
                    .checked_mul(128)
                    .ok_or_else(|| "Invalid MQTT packet length.".to_owned())?;
            }
            if !complete_length {
                if length_bytes == 4 {
                    return Err("Invalid MQTT packet length.".to_owned());
                }
                break;
            }
            if remaining > MAX_MQTT_PACKET_SIZE {
                return Err("MQTT packet exceeds the 1 MiB safety limit.".to_owned());
            }
            let packet_end = cursor + 1 + length_bytes + remaining;
            if packet_end > self.buffer.len() {
                break;
            }
            let body_start = cursor + 1 + length_bytes;
            packets.push(MqttPacket {
                packet_type: header >> 4,
                body: self.buffer[body_start..packet_end].to_vec(),
            });
            cursor = packet_end;
        }
        self.buffer.drain(..cursor);
        if self.buffer.len() > MAX_MQTT_PACKET_SIZE + 5 {
            return Err("Incomplete MQTT packet exceeds the safety limit.".to_owned());
        }
        Ok(packets)
    }
}

fn parse_mqtt_publish(body: &[u8]) -> Option<(String, &[u8])> {
    if body.len() < 2 {
        return None;
    }
    let topic_length = u16::from_be_bytes([body[0], body[1]]) as usize;
    let topic_end = 2 + topic_length;
    if topic_end > body.len() {
        return None;
    }
    let topic = std::str::from_utf8(&body[2..topic_end]).ok()?.to_owned();
    Some((topic, &body[topic_end..]))
}

fn mqtt_connect_packet(client_id: &str) -> Vec<u8> {
    let mut body = Vec::new();
    mqtt_string(&mut body, "MQTT");
    body.extend_from_slice(&[4, 2, 0, 30]);
    mqtt_string(&mut body, client_id);
    mqtt_packet(0x10, body)
}

fn mqtt_subscribe_packet(topic: &str) -> Vec<u8> {
    let mut body = vec![0, 1];
    mqtt_string(&mut body, topic);
    body.push(0);
    mqtt_packet(0x82, body)
}

fn mqtt_publish_packet(topic: &str, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(topic.len() + payload.len() + 2);
    mqtt_string(&mut body, topic);
    body.extend_from_slice(payload);
    mqtt_packet(0x30, body)
}

fn mqtt_string(buffer: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    buffer.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    buffer.extend_from_slice(bytes);
}

fn mqtt_packet(header: u8, body: Vec<u8>) -> Vec<u8> {
    let mut packet = vec![header];
    let mut remaining = body.len();
    loop {
        let mut byte = (remaining % 128) as u8;
        remaining /= 128;
        if remaining > 0 {
            byte |= 0x80;
        }
        packet.push(byte);
        if remaining == 0 {
            break;
        }
    }
    packet.extend_from_slice(&body);
    packet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_exact_256_bit_room_tokens() {
        assert!(is_valid_token(&"a".repeat(64)));
        assert!(is_valid_token(&"F".repeat(64)));
        assert!(!is_valid_token(&"g".repeat(64)));
        assert!(!is_valid_token(&"a".repeat(63)));
    }

    #[test]
    fn mqtt_decoder_handles_fragmented_and_coalesced_packets() {
        let first = mqtt_packet(0xd0, vec![]);
        let second = mqtt_packet(0xd0, vec![]);
        let mut decoder = MqttDecoder::default();
        assert!(decoder.push(&first[..1]).unwrap().is_empty());
        let mut tail = first[1..].to_vec();
        tail.extend_from_slice(&second);
        let packets = decoder.push(&tail).unwrap();
        assert_eq!(packets.len(), 2);
        assert!(packets.iter().all(|packet| packet.packet_type == 13));
    }

    #[test]
    fn mqtt_packets_encode_remaining_lengths_and_topic() {
        let topic = "binary-maze/v1/test";
        let packet = mqtt_publish_packet(topic, b"{}");
        let mut decoder = MqttDecoder::default();
        let packets = decoder.push(&packet).unwrap();
        assert_eq!(packets.len(), 1);
        assert_eq!(
            parse_mqtt_publish(&packets[0].body),
            Some((topic.to_owned(), &b"{}"[..]))
        );
    }

    #[test]
    #[ignore = "requires network access to the configured MQTT broker and STUN"]
    fn desktop_peers_exchange_seed_and_data_channel_messages() {
        let token = generate_room_token().unwrap();
        let host = PvpSession::start(PvpConfig {
            role: PvpRole::Host,
            token: token.clone(),
            seed: "Desktop E2E".to_owned(),
            broker_url: "wss://broker.emqx.io:8084/mqtt".to_owned(),
            turn_url: String::new(),
            turn_username: String::new(),
            turn_credential: String::new(),
        })
        .unwrap();
        let guest = PvpSession::start(PvpConfig {
            role: PvpRole::Guest,
            token,
            seed: String::new(),
            broker_url: "wss://broker.emqx.io:8084/mqtt".to_owned(),
            turn_url: String::new(),
            turn_username: String::new(),
            turn_credential: String::new(),
        })
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(45);
        let mut host_started = false;
        let mut guest_started = false;
        let mut sent = false;
        let mut received = false;

        while std::time::Instant::now() < deadline && !received {
            for event in host.poll() {
                match event {
                    NetEvent::Started(seed) => {
                        assert_eq!(seed, "Desktop E2E");
                        host_started = true;
                    }
                    NetEvent::Status(status) => {
                        assert!(!status.starts_with("MQTT connection failed"), "{status}");
                    }
                    _ => {}
                }
            }
            for event in guest.poll() {
                match event {
                    NetEvent::Started(seed) => {
                        assert_eq!(seed, "Desktop E2E");
                        guest_started = true;
                    }
                    NetEvent::PeerMessage(message)
                        if message.get("type").and_then(Value::as_str) == Some("probe") =>
                    {
                        received = true;
                    }
                    NetEvent::Status(status) => {
                        assert!(!status.starts_with("MQTT connection failed"), "{status}");
                    }
                    _ => {}
                }
            }
            if host_started && guest_started && !sent {
                host.send(&json!({ "type": "probe" })).unwrap();
                sent = true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        assert!(host_started && guest_started && received);
    }
}
