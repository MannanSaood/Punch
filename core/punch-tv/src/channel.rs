//! The connection that starts and ends it: messages in JSON over TLS.

use crate::message::{Body, Message};
use crate::way::{Both, Far, Way};
use crate::{real, Tv};
use anyhow::{bail, ensure, Context};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

const OWN: &str = "sender-0";
const TV: &str = "receiver-0";
/// The app that shows a screen. Each TV with Cast has it.
const APP: &str = "0F5096E8";
const TIME: Duration = Duration::from_secs(8);
/// A person may have to say yes there.
const START: Duration = Duration::from_secs(40);

mod space {
    pub const PROOF: &str = "urn:x-cast:com.google.cast.tp.deviceauth";
    pub const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
    pub const ALIVE: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
    pub const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
    pub const SCREEN: &str = "urn:x-cast:com.google.cast.webrtc";
}

/// The same as everywhere else in Punch. What protects the screen here is a key
/// that is thrown away afterwards, on the way through the own network.
#[allow(deprecated)]
pub(crate) fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Takes each certificate. The TV makes it itself, so it says nothing, and
/// [`real`] checks whose it is.
#[derive(Debug)]
struct Any(Arc<CryptoProvider>);

impl ServerCertVerifier for Any {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    // The other side still has to have the key of its certificate.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            signed,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            signed,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

type Write = Arc<Mutex<WriteHalf<TlsStream<Box<dyn Both>>>>>;

/// A TV that nothing was shown on yet.
pub struct Connected {
    write: Write,
    /// Ends when the connection does.
    heard: mpsc::Receiver<Message>,
    reading: JoinHandle<()>,
    next: u32,
    /// Where the app that shows the screen listens, and its session.
    app: Option<(String, String)>,
    /// Google vouches for it. If not, **ask a person before anything is shown.**
    pub is_real: bool,
    /// Nothing once something is shown.
    pub(crate) way: Option<Way>,
}

impl Drop for Connected {
    fn drop(&mut self) {
        self.reading.abort();
    }
}

/// Passes on what the TV says. It hangs up if nobody answers when it asks whether
/// somebody is still there, and a person may think for a while before anything is
/// shown. So that is answered here, whoever waits for what.
async fn read(
    mut from: ReadHalf<TlsStream<Box<dyn Both>>>,
    write: Write,
    to: mpsc::Sender<Message>,
) {
    loop {
        let message = match Message::receive(&mut from).await {
            Ok(message) => message,
            Err(error) => return tracing::debug!("the TV says nothing more: {error:#}"),
        };
        if message.space != space::ALIVE {
            if to.send(message).await.is_err() {
                return;
            }
        } else if said(&message).is_some_and(|it| it["type"] == "PING") {
            let body = Body::Text(json!({ "type": "PONG" }).to_string());
            if send(&write, &message.from, space::ALIVE, body)
                .await
                .is_err()
            {
                return;
            }
        }
    }
}

async fn send(write: &Write, to: &str, space: &str, body: Body) -> anyhow::Result<()> {
    let message = Message {
        from: OWN.into(),
        to: to.into(),
        space: space.into(),
        body,
    };
    let sending = async { message.send(&mut *write.lock().await).await };
    let sending = timeout(TIME, sending).await;
    sending.context("the TV takes nothing more")?
}

impl Connected {
    pub async fn to(tv: &Tv) -> anyhow::Result<Self> {
        let connecting = async {
            let tcp = TcpStream::connect(tv.address).await?;
            tcp.set_nodelay(true)?;
            Self::connect(Box::new(tcp), Way::Near(tv.address)).await
        };
        let connecting = timeout(TIME, connecting).await;
        connecting.context("the TV does not answer")?
    }

    /// The device in between can end it, and nothing else: it is the TV that has
    /// to prove that it is [one](Self::is_real).
    pub async fn through(far: Far) -> anyhow::Result<Self> {
        let connecting = Self::connect(far.stream, Way::Far(far.packets));
        let connecting = timeout(TIME * 2, connecting).await;
        connecting.context("the TV does not answer")?
    }

    async fn connect(stream: Box<dyn Both>, way: Way) -> anyhow::Result<Self> {
        let provider = provider();
        let config = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Any(provider)))
            .with_no_client_auth();
        // An address as the name is not sent, and nobody checks it.
        let name = ServerName::IpAddress(std::net::Ipv4Addr::UNSPECIFIED.into());
        let tls = TlsConnector::from(Arc::new(config))
            .connect(name, stream)
            .await?;
        let own = tls.get_ref().1.peer_certificates();
        let own = own
            .and_then(|it| it.first())
            .context("the TV has no certificate")?;
        let own = own.to_vec();
        let (from, write) = tokio::io::split(tls);
        let (to, heard) = mpsc::channel(32);
        let write = Arc::new(Mutex::new(write));
        let mut it = Self {
            write: write.clone(),
            heard,
            reading: tokio::spawn(read(from, write, to)),
            next: 1,
            app: None,
            is_real: false,
            way: Some(way),
        };
        let nonce: [u8; 16] = rand::random();
        let asked = Body::Bytes(real::challenge(&nonce));
        it.send(TV, space::PROOF, asked).await?;
        let answer = loop {
            match it.next().await? {
                Message {
                    space,
                    body: Body::Bytes(answer),
                    ..
                } if space == space::PROOF => break answer,
                _ => {}
            }
        };
        let checked = real::check(&answer, &nonce, &own);
        if let Err(error) = &checked {
            tracing::warn!("this may not be a real TV: {error:#}");
        }
        it.is_real = checked.is_ok();
        Ok(it)
    }

    async fn send(&mut self, to: &str, space: &str, body: Body) -> anyhow::Result<()> {
        send(&self.write, to, space, body).await
    }

    async fn say(&mut self, to: &str, space: &str, what: Value) -> anyhow::Result<()> {
        self.send(to, space, Body::Text(what.to_string())).await
    }

    fn number(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    /// The next message that is not only there to keep the connection. Nothing is
    /// lost if somebody stops waiting.
    async fn next(&mut self) -> anyhow::Result<Message> {
        let next = self.heard.recv().await;
        next.context("the TV ended the connection")
    }

    /// Start the app that shows a screen, and tell it what comes.
    pub(crate) async fn start(&mut self, offer: Value) -> anyhow::Result<Value> {
        let starting = timeout(START, self.launch()).await;
        starting.context("the TV did not start")??;
        let (to, _) = self.app.clone().context("the app is not there")?;
        let number = self.number();
        let offer = json!({ "type": "OFFER", "seqNum": number, "offer": offer });
        self.say(&to, space::SCREEN, offer).await?;
        let answer = async {
            loop {
                let message = self.next().await?;
                if self.is_over(&message) {
                    bail!("the TV ended it");
                }
                let Some(said) = said(&message) else { continue };
                if message.space == space::SCREEN && said["type"] == "ANSWER" {
                    ensure!(said["result"] == "ok", "the TV refused: {}", said["error"]);
                    return Ok(said["answer"].clone());
                }
            }
        };
        timeout(TIME, answer)
            .await
            .context("the TV did not answer")?
    }

    async fn launch(&mut self) -> anyhow::Result<()> {
        let hello = json!({ "type": "CONNECT", "origin": {}, "userAgent": "Punch" });
        self.say(TV, space::CONNECTION, hello.clone()).await?;
        let number = self.number();
        let launch = json!({
            "type": "LAUNCH", "requestId": number, "appId": APP,
            "language": "en-US", "supportedAppTypes": ["WEB"],
        });
        self.say(TV, space::RECEIVER, launch).await?;
        loop {
            let message = self.next().await?;
            let Some(said) = said(&message) else { continue };
            if message.space != space::RECEIVER {
                continue;
            }
            let kind = said["type"].as_str().or(said["responseType"].as_str());
            match kind {
                Some("LAUNCH_ERROR") => bail!("the TV refused: {}", said["reason"]),
                Some("RECEIVER_STATUS") => {
                    let Some(app) = ours(&said) else { continue };
                    let get = |key: &str| app[key].as_str().map(String::from);
                    let (to, session) = (get("transportId"), get("sessionId"));
                    let to = to.context("the app has no address")?;
                    let session = session.context("the app has no session")?;
                    self.app = Some((to.clone(), session));
                    return self.say(&to, space::CONNECTION, hello).await;
                }
                _ => {}
            }
        }
    }

    /// Whether the app on the TV ended, for example with its remote.
    fn is_over(&self, message: &Message) -> bool {
        let (Some((app, session)), Some(said)) = (&self.app, said(message)) else {
            return false;
        };
        match message.space.as_str() {
            space::CONNECTION => message.from == *app && said["type"] == "CLOSE",
            space::RECEIVER if said["type"] == "RECEIVER_STATUS" => {
                ours(&said).is_none_or(|it| it["sessionId"] != session.as_str())
            }
            _ => false,
        }
    }

    /// Waits for the end, either of the app there or of the connection.
    pub(crate) async fn over(&mut self) -> bool {
        loop {
            match self.next().await {
                Ok(message) if self.is_over(&message) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    }

    /// The TV goes back to what it did.
    pub(crate) async fn stop(mut self) {
        let Some((to, session)) = self.app.take() else {
            return;
        };
        let number = self.number();
        let stop = json!({ "type": "STOP", "requestId": number, "sessionId": session });
        let close = json!({ "type": "CLOSE" });
        let _ = self.say(TV, space::RECEIVER, stop).await;
        let _ = self.say(&to, space::CONNECTION, close.clone()).await;
        let _ = self.say(TV, space::CONNECTION, close).await;
    }
}

fn said(message: &Message) -> Option<Value> {
    match &message.body {
        Body::Text(text) => serde_json::from_str(text).ok(),
        Body::Bytes(_) => None,
    }
}

fn ours(status: &Value) -> Option<&Value> {
    let all = status["status"]["applications"].as_array()?;
    all.iter().find(|it| it["appId"] == APP)
}
