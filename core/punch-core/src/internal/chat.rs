//! punch generate / punch connect — a line-by-line chat between two devices.

use super::peer::{
    check_uses, follow_path, kind, Ending, Hosting, Joined, Patience, Purpose, CLOSE_DONE,
    CLOSE_FAILED,
};
use crate::code::PairingCode;
use crate::logger::{ConnectionType, SessionLog};
use crate::{
    CancellationToken, ConnectionKind, ConnectionResult, Failure, FailureKind, OperationContext,
    SessionEvent,
};
use anyhow::Context;
use iroh::endpoint::{Connection, ReadExactError, RecvStream, SendStream};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

/// Longer lines are sent as several messages.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(5);
/// More input counts as waiting if it can be read within this time. Reading
/// stdin goes through another thread, so it is never there at once.
const INPUT_GRACE: Duration = Duration::from_millis(250);

/// The side that made the code, once it is ready to share.
pub struct ChatHost {
    hosting: Hosting,
    context: OperationContext,
}

impl ChatHost {
    pub async fn open(server: &str, context: OperationContext) -> anyhow::Result<Self> {
        Ok(Self {
            hosting: Hosting::open(server, Purpose::Chat, &context).await?,
            context,
        })
    }

    pub fn code(&self) -> &PairingCode {
        self.hosting.code()
    }

    /// Chat with `uses` guests, one after another. A chat that breaks off does
    /// not count, so its guest can come back with the same code.
    pub async fn run<R, W>(
        mut self,
        uses: u32,
        log: bool,
        mut reader: R,
        mut writer: W,
    ) -> anyhow::Result<ConnectionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        check_uses(uses)?;
        let result = self.serve(uses, log, &mut reader, &mut writer).await;
        self.hosting.close().await;
        result
    }

    async fn serve<R, W>(
        &mut self,
        uses: u32,
        log: bool,
        reader: &mut R,
        writer: &mut W,
    ) -> anyhow::Result<ConnectionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut total = ConnectionResult {
            connection: ConnectionKind::Direct,
            bytes_sent: 0,
            bytes_received: 0,
        };
        let mut remaining = uses;
        let mut met_someone = false;
        while remaining > 0 {
            let connection = if met_someone {
                // What is typed now was meant for the guest who just left.
                tokio::select! {
                    connection = self.hosting.next(&(), Patience::None, &self.context) => connection?,
                    never = discard(reader) => match never {},
                }
            } else {
                self.hosting
                    .next(&(), Patience::None, &self.context)
                    .await?
            };
            met_someone = true;
            let talking = talk(
                &connection,
                Role::Host,
                log.then_some(""),
                reader,
                writer,
                &self.context,
            );
            let (result, end) = self.hosting.while_hosting(talking).await?;
            total.connection = result.connection;
            total.bytes_sent += result.bytes_sent;
            total.bytes_received += result.bytes_received;
            match end {
                End::WeLeft => break,
                End::TheyLeft => remaining -= 1,
                End::Lost => {
                    self.context.emit(SessionEvent::State {
                        state: "connection_lost".into(),
                    });
                    self.context.emit(SessionEvent::Warning {
                        message: "The connection was lost. The code still works: the other \
                                  device can run the same command again."
                            .into(),
                    });
                }
            }
        }
        Ok(total)
    }
}

/// The side that typed the code.
pub async fn join<R, W>(
    server: &str,
    code: &str,
    log: bool,
    reader: R,
    writer: W,
    context: OperationContext,
) -> anyhow::Result<ConnectionResult>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let joined = Joined::open(server, code, Purpose::Chat, &context).await?;
    ChatGuest::new(joined, context)
        .run(log, reader, writer)
        .await
}

/// The side that entered the code, before the chat starts.
pub struct ChatGuest {
    joined: Joined<()>,
    context: OperationContext,
}

impl ChatGuest {
    pub(crate) fn new(joined: Joined<()>, context: OperationContext) -> Self {
        Self { joined, context }
    }

    /// Chat until either side leaves. The end of `reader` means that this side
    /// does.
    pub async fn run<R, W>(
        self,
        log: bool,
        mut reader: R,
        mut writer: W,
    ) -> anyhow::Result<ConnectionResult>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let connection = self.joined.connect(&self.context).await?;
        let talked = talk(
            &connection,
            Role::Guest,
            log.then_some(""),
            &mut reader,
            &mut writer,
            &self.context,
        )
        .await;
        self.joined.close().await;
        let (result, end) = talked?;
        anyhow::ensure!(
            end != End::Lost,
            Failure::new(
                FailureKind::Lost,
                "the connection was lost; run the same command again to reconnect"
            )
        );
        Ok(result)
    }
}

/// A chat with a paired device. `log` is its name if the chat goes in the log.
pub(crate) async fn with_device<R, W>(
    connection: &Connection,
    role: Role,
    log: Option<&str>,
    reader: &mut R,
    writer: &mut W,
    context: &OperationContext,
) -> anyhow::Result<ConnectionResult>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let (result, end) = talk(connection, role, log, reader, writer, context).await?;
    anyhow::ensure!(
        end != End::Lost,
        Failure::new(FailureKind::Lost, "the connection was lost")
    );
    Ok(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Host,
    Guest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    WeLeft,
    TheyLeft,
    Lost,
}

#[derive(Default)]
struct Progress {
    sent: AtomicU64,
    received: AtomicU64,
    relayed: AtomicBool,
    we_left: AtomicBool,
}

/// One conversation, including its record in the local log.
async fn talk<R, W>(
    connection: &Connection,
    role: Role,
    log: Option<&str>,
    reader: &mut R,
    writer: &mut W,
    context: &OperationContext,
) -> anyhow::Result<(ConnectionResult, End)>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let started_at = chrono::Utc::now();
    let progress = Progress::default();
    let end = tokio::select! {
        end = converse(connection, role, reader, writer, context, &progress) => end,
        never = follow_path(connection, &progress.relayed) => match never {},
    };
    let result = ConnectionResult {
        connection: kind(&progress.relayed),
        bytes_sent: progress.sent.load(Ordering::Relaxed),
        bytes_received: progress.received.load(Ordering::Relaxed),
    };
    if let Some(device) = log {
        let entry = SessionLog {
            session_id: uuid::Uuid::new_v4().to_string(),
            token_code: String::new(),
            connection_type: match result.connection {
                ConnectionKind::Direct => ConnectionType::Direct,
                ConnectionKind::Relay => ConnectionType::Relay,
            },
            started_at,
            ended_at: chrono::Utc::now(),
            bytes_sent: result.bytes_sent,
            bytes_received: result.bytes_received,
            device: device.to_string(),
        };
        crate::logger::write_log(entry).await?;
    }
    let end = end?;
    if end == End::TheyLeft {
        context.emit(SessionEvent::State {
            state: "peer_left".into(),
        });
    }
    Ok((result, end))
}

async fn converse<R, W>(
    connection: &Connection,
    role: Role,
    reader: &mut R,
    writer: &mut W,
    context: &OperationContext,
    progress: &Progress,
) -> anyhow::Result<End>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let streams = context.cancellable(async {
        Ok(match role {
            Role::Host => {
                let (mut send, recv) = connection.open_bi().await?;
                // The guest only learns about the stream once it carries data.
                write_message(&mut send, "").await?;
                (send, recv)
            }
            Role::Guest => connection.accept_bi().await?,
        })
    });
    let (mut send, mut recv) = match streams.await {
        Ok(streams) => streams,
        Err(error) if context.cancellation_token().is_cancelled() => {
            connection.close(CLOSE_DONE.into(), b"left");
            return Err(error);
        }
        Err(error) => return ended(connection, progress, error),
    };

    let result = {
        let they_left = CancellationToken::new();
        let speaking = async {
            speak(&mut send, reader, &they_left, context, progress).await?;
            let _ = send.finish();
            anyhow::Ok(())
        };
        let listening = listen(&mut recv, writer, context, progress);
        tokio::pin!(speaking, listening);
        let talking = async {
            tokio::select! {
                spoken = &mut speaking => {
                    spoken?;
                    // The other side answers by leaving too, which ends `listen`.
                    let heard = tokio::time::timeout(GOODBYE_TIMEOUT, listening).await;
                    heard.unwrap_or(Ok(()))
                }
                heard = &mut listening => {
                    heard?;
                    // The other side still shows what was typed before it left.
                    they_left.cancel();
                    match tokio::time::timeout(GOODBYE_TIMEOUT, speaking).await {
                        Ok(Err(error)) if connection.close_reason().is_none() => Err(error),
                        // It left on purpose, so it is free to stop listening.
                        _ => Ok(()),
                    }
                }
            }
        };
        let cancellation = context.cancellation_token();
        tokio::select! {
            result = talking => result,
            // `speak` finishes its message first, unless the other side is stuck.
            _ = async {
                cancellation.cancelled().await;
                tokio::time::sleep(GOODBYE_TIMEOUT).await;
            } => {
                progress.we_left.store(true, Ordering::Relaxed);
                Ok(())
            }
        }
    };
    match result {
        Ok(()) => {
            // Closing now would throw away messages that are still on their way.
            let _ = send.finish();
            let _ = tokio::time::timeout(GOODBYE_TIMEOUT, send.stopped()).await;
            connection.close(CLOSE_DONE.into(), b"left");
            Ok(if progress.we_left.load(Ordering::Relaxed) {
                End::WeLeft
            } else {
                End::TheyLeft
            })
        }
        Err(error) => {
            let end = ended(connection, progress, error);
            connection.close(CLOSE_FAILED.into(), b"chat failed");
            end
        }
    }
}

/// An error on a stream is often only a sign that the connection is over.
fn ended(
    connection: &Connection,
    progress: &Progress,
    error: anyhow::Error,
) -> anyhow::Result<End> {
    match connection.close_reason().as_ref().map(Ending::of) {
        Some(Ending::Lost) => Ok(End::Lost),
        Some(_) if progress.we_left.load(Ordering::Relaxed) => Ok(End::WeLeft),
        Some(Ending::Finished) => Ok(End::TheyLeft),
        _ => Err(error),
    }
}

/// Send the input until we leave, or until the other side has left and no more
/// input is waiting. Only stops between messages, so that none is cut short.
async fn speak<R: AsyncBufRead + Unpin>(
    send: &mut SendStream,
    reader: &mut R,
    they_left: &CancellationToken,
    context: &OperationContext,
    progress: &Progress,
) -> anyhow::Result<()> {
    let cancellation = context.cancellation_token();
    let mut line = Vec::new();
    loop {
        // A long line arrives in pieces, and each gets the full grace period.
        let input = tokio::select! {
            biased;
            _ = cancellation.cancelled() => &[],
            input = reader.fill_buf() => input.context("could not read the input")?,
            _ = async {
                they_left.cancelled().await;
                tokio::time::sleep(INPUT_GRACE).await;
            } => return Ok(()),
        };
        let line_end = input.iter().position(|byte| *byte == b'\n');
        let count = line_end.map_or(input.len(), |index| index + 1);
        line.extend_from_slice(&input[..count]);
        reader.consume(count);
        let over = count == 0;
        if line_end.is_none() && !over {
            continue;
        }
        let text = String::from_utf8_lossy(&line).into_owned();
        line.clear();
        for part in split(text.trim_end()) {
            if cancellation.is_cancelled() {
                break;
            }
            write_message(send, part).await?;
            progress
                .sent
                .fetch_add(part.len() as u64, Ordering::Relaxed);
            context.emit(SessionEvent::PeerMessage {
                direction: "sent".into(),
                text: part.into(),
            });
        }
        if over {
            progress.we_left.store(true, Ordering::Relaxed);
            return Ok(());
        }
    }
}

async fn listen<W: AsyncWrite + Unpin>(
    recv: &mut RecvStream,
    writer: &mut W,
    context: &OperationContext,
    progress: &Progress,
) -> anyhow::Result<()> {
    while let Some(message) = read_message(recv).await? {
        if message.is_empty() {
            continue;
        }
        progress
            .received
            .fetch_add(message.len() as u64, Ordering::Relaxed);
        let text = printable(&message);
        writer.write_all(format!("< {text}\n").as_bytes()).await?;
        writer.flush().await?;
        context.emit(SessionEvent::PeerMessage {
            direction: "received".into(),
            text,
        });
    }
    Ok(())
}

async fn discard<R: AsyncBufRead + Unpin>(reader: &mut R) -> Infallible {
    let mut line = Vec::new();
    while matches!(reader.read_until(b'\n', &mut line).await, Ok(count) if count > 0) {
        line.clear();
    }
    std::future::pending().await
}

async fn write_message(send: &mut SendStream, text: &str) -> anyhow::Result<()> {
    send.write_u32(text.len() as u32).await?;
    send.write_all(text.as_bytes()).await?;
    Ok(())
}

/// `None` means that the other side finished on purpose.
async fn read_message(recv: &mut RecvStream) -> anyhow::Result<Option<Vec<u8>>> {
    let mut length = [0; 4];
    match recv.read_exact(&mut length).await {
        Ok(()) => {}
        Err(ReadExactError::FinishedEarly(0)) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let length = u32::from_be_bytes(length) as usize;
    anyhow::ensure!(
        length <= MAX_MESSAGE_BYTES,
        "the other device sent a message that is too long"
    );
    let mut message = vec![0; length];
    recv.read_exact(&mut message).await?;
    Ok(Some(message))
}

/// Split at character boundaries. Empty text has no parts.
fn split(mut text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    while !text.is_empty() {
        let mut end = text.len().min(MAX_MESSAGE_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let (part, rest) = text.split_at(end);
        parts.push(part);
        text = rest;
    }
    parts
}

/// The other device must not be able to control this terminal, or to make its
/// text look like something Punch printed.
fn printable(message: &[u8]) -> String {
    String::from_utf8_lossy(message)
        .chars()
        .map(|character| {
            if character.is_control() && character != '\t' {
                char::REPLACEMENT_CHARACTER
            } else {
                character
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::peer::testing::connected;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use std::time::Instant;
    use tokio::io::{AsyncRead, AsyncReadExt, BufReader, DuplexStream, ReadBuf};

    struct Person {
        keyboard: DuplexStream,
        screen: DuplexStream,
        context: OperationContext,
        talk: tokio::task::JoinHandle<anyhow::Result<(ConnectionResult, End)>>,
    }

    impl Person {
        fn new(connection: Connection, role: Role) -> Self {
            let (keyboard, input) = tokio::io::duplex(1 << 20);
            let (mut output, screen) = tokio::io::duplex(1 << 20);
            let context = OperationContext::default();
            let inner = context.clone();
            let talk = tokio::spawn(async move {
                let mut input = BufReader::new(input);
                talk(&connection, role, None, &mut input, &mut output, &inner).await
            });
            Self {
                keyboard,
                screen,
                context,
                talk,
            }
        }

        async fn sees(&mut self, expected: &str) {
            let mut seen = vec![0; expected.len()];
            within(self.screen.read_exact(&mut seen)).await.unwrap();
            assert_eq!(String::from_utf8_lossy(&seen), expected);
        }

        async fn end(self) -> (ConnectionResult, End, String) {
            let (result, end) = within(self.talk).await.unwrap().unwrap();
            let mut rest = String::new();
            let mut screen = self.screen;
            within(screen.read_to_string(&mut rest)).await.unwrap();
            (result, end, rest)
        }
    }

    async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(20), future)
            .await
            .expect("timed out")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn messages_go_both_ways_and_leaving_ends_both_sides() {
        for guest_leaves in [false, true] {
            let (_a, host, _b, guest) = connected(Purpose::Chat).await;
            let mut host = Person::new(host, Role::Host);
            let mut guest = Person::new(guest, Role::Guest);
            // The host is silent at first.
            guest
                .keyboard
                .write_all("hello\n\n  héllo  \r\n".as_bytes())
                .await
                .unwrap();
            host.sees("< hello\n<   héllo\n").await;
            host.keyboard.write_all(b"hi\n").await.unwrap();
            guest.sees("< hi\n").await;

            let (leaver, stayer) = if guest_leaves {
                (&guest, &host)
            } else {
                (&host, &guest)
            };
            leaver.context.cancellation_token().cancel();
            assert!(!stayer.context.cancellation_token().is_cancelled());
            let (host_result, host_end, _) = host.end().await;
            let (guest_result, guest_end, _) = guest.end().await;
            assert_eq!(host_result.bytes_received, guest_result.bytes_sent);
            assert_eq!(host_result.bytes_sent, 2);
            assert_eq!(host_result.connection, ConnectionKind::Direct);
            let expected = (End::WeLeft, End::TheyLeft);
            let ends = if guest_leaves {
                (guest_end, host_end)
            } else {
                (host_end, guest_end)
            };
            assert_eq!(ends, expected);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_lost_when_both_inputs_end_at_once() {
        for _ in 0..20 {
            let (_a, host, _b, guest) = connected(Purpose::Chat).await;
            let mut host = Person::new(host, Role::Host);
            let mut guest = Person::new(guest, Role::Guest);
            let long = "x".repeat(200_000);
            let (first, second) = (format!("from host\n{long}\n"), format!("{long}\nbye\n"));
            host.keyboard.write_all(first.as_bytes()).await.unwrap();
            guest.keyboard.write_all(second.as_bytes()).await.unwrap();
            host.keyboard.shutdown().await.unwrap();
            guest.keyboard.shutdown().await.unwrap();
            let (host, guest) = tokio::join!(host.end(), guest.end());
            assert!(guest.2.starts_with("< from host\n"));
            assert_eq!(guest.2.matches('x').count(), 200_000);
            assert_eq!(host.2.matches('x').count(), 200_000);
            assert!(host.2.ends_with("< bye\n"));
        }
    }

    /// Like the real stdin, never ready at the first attempt. That attempt also
    /// holds up the chat until `start`, so what arrives before it is there first.
    struct Hesitant<R> {
        input: R,
        start: Option<std::sync::mpsc::Receiver<()>>,
        /// How long each read takes.
        pause: Duration,
        ready: bool,
    }

    impl<R: AsyncRead + Unpin> AsyncRead for Hesitant<R> {
        fn poll_read(
            mut self: Pin<&mut Self>,
            task: &mut Context<'_>,
            buffer: &mut ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            if let Some(start) = self.start.take() {
                let waiting = || start.recv_timeout(Duration::from_secs(20));
                tokio::task::block_in_place(waiting).expect("the other side did not leave");
            }
            self.ready = !self.ready;
            if self.ready {
                task.waker().wake_by_ref();
                return Poll::Pending;
            }
            tokio::task::block_in_place(|| std::thread::sleep(self.pause));
            Pin::new(&mut self.input).poll_read(task, buffer)
        }
    }

    /// Chat with someone who says "hi" and leaves before any `input` is read.
    /// Returns how the chat ended, how long that took from when they left, and
    /// what they still received.
    async fn answer_someone_who_left<R>(
        role: Role,
        input: R,
        pause: Duration,
    ) -> (End, Duration, Vec<Vec<u8>>)
    where
        R: AsyncRead + Unpin,
    {
        let (_a, host, _b, guest) = connected(Purpose::Chat).await;
        let (ours, theirs) = match role {
            Role::Host => (host, guest),
            Role::Guest => (guest, host),
        };
        let (left, start) = std::sync::mpsc::channel();
        let hearing = tokio::spawn(async move {
            let (mut send, mut recv) = match role {
                Role::Host => theirs.accept_bi().await?,
                Role::Guest => theirs.open_bi().await?,
            };
            write_message(&mut send, "hi").await?;
            send.finish()?;
            // Resolves once our device has everything, including the end.
            anyhow::ensure!(send.stopped().await?.is_none(), "it was refused");
            left.send(())?;
            let left_at = Instant::now();
            let mut heard = Vec::new();
            while let Some(message) = read_message(&mut recv).await? {
                heard.push(message);
            }
            heard.retain(|message| !message.is_empty());
            anyhow::Ok((left_at, heard))
        });
        let mut input = BufReader::new(Hesitant {
            input,
            start: Some(start),
            pause,
            ready: false,
        });
        let mut output = Vec::new();
        let context = OperationContext::default();
        let talking = talk(&ours, role, None, &mut input, &mut output, &context);
        let (_, end) = within(talking).await.unwrap();
        let ended_at = Instant::now();
        assert_eq!(output, b"< hi\n");
        let (left_at, heard) = within(hearing).await.unwrap().unwrap();
        (end, ended_at - left_at, heard)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn input_that_is_waiting_when_the_other_side_leaves_is_still_sent() {
        // The long line takes many reads. The slow ones need longer for it than
        // `INPUT_GRACE`, which must not look like the end of the input.
        for (length, pause) in [(200_000, Duration::ZERO), (40_000, INPUT_GRACE / 2)] {
            let text = format!("first\n{}\nlast\n", "x".repeat(length));
            for role in [Role::Host, Role::Guest] {
                let (end, _, heard) = answer_someone_who_left(role, text.as_bytes(), pause).await;
                let heard = heard.concat();
                assert_eq!(heard.len(), text.len() - 3, "{role:?} {pause:?}");
                assert!(heard == text.replace('\n', "").as_bytes(), "{role:?}");
                // The input is over as well, so we have left too.
                assert_eq!(end, End::WeLeft, "{role:?}");
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn nobody_waits_for_a_keyboard_after_the_other_side_left() {
        for role in [Role::Host, Role::Guest] {
            let (mut keyboard, input) = tokio::io::duplex(64);
            keyboard.write_all(b"bye\nunfinished").await.unwrap();
            let (end, delay, heard) = answer_someone_who_left(role, input, Duration::ZERO).await;
            assert!(delay < GOODBYE_TIMEOUT / 2, "{role:?}: {delay:?}");
            assert_eq!(heard, [b"bye"], "{role:?}");
            assert_eq!(end, End::TheyLeft, "{role:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn input_without_an_end_does_not_keep_a_chat_open() {
        let endless = tokio::io::repeat(b'\n');
        let (end, delay, _) = answer_someone_who_left(Role::Guest, endless, Duration::ZERO).await;
        assert!(delay < GOODBYE_TIMEOUT * 2, "{delay:?}");
        assert_eq!(end, End::TheyLeft);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn leaving_does_not_cut_a_message_short() {
        let (_a, host, _b, guest) = connected(Purpose::Chat).await;
        let Person {
            mut keyboard,
            context,
            talk,
            ..
        } = Person::new(host, Role::Host);
        let mut events = context.subscribe();
        let line = format!("{}\n", "x".repeat(60_000));
        let typing =
            tokio::spawn(async move { while keyboard.write_all(line.as_bytes()).await.is_ok() {} });
        let (mut send, mut recv) = guest.accept_bi().await.unwrap();
        // The guest does not read, so the host gets stuck in a message.
        while tokio::time::timeout(Duration::from_millis(500), events.recv())
            .await
            .is_ok()
        {}
        context.cancellation_token().cancel();
        tokio::time::sleep(Duration::from_millis(100)).await;
        while let Some(message) = within(read_message(&mut recv)).await.unwrap() {
            assert!(message.is_empty() || message.len() == 60_000);
        }
        send.finish().unwrap();
        let (_, end) = within(talk).await.unwrap().unwrap();
        assert_eq!(end, End::WeLeft);
        within(typing).await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_guest_cannot_control_the_terminal_or_send_huge_messages() {
        let (_a, host, _b, guest) = connected(Purpose::Chat).await;
        let mut host = Person::new(host, Role::Host);
        let (mut send, _recv) = guest.accept_bi().await.unwrap();
        write_message(&mut send, "a\x1b[2J\r\n> fake\tb\u{9b}c")
            .await
            .unwrap();
        host.sees("< a\u{fffd}[2J\u{fffd}\u{fffd}> fake\tb\u{fffd}c\n")
            .await;
        send.write_u32(u32::MAX).await.unwrap();
        let error = within(host.talk).await.unwrap().unwrap_err();
        assert!(error.to_string().contains("too long"), "{error:#}");
        within(guest.closed()).await;
    }

    #[test]
    fn long_lines_are_split_between_characters() {
        let text = "é".repeat(MAX_MESSAGE_BYTES);
        let odd = format!("a{text}");
        let parts = split(&odd);
        assert_eq!(parts.concat(), odd);
        assert!(parts.iter().all(|part| part.len() <= MAX_MESSAGE_BYTES));
        assert!(split("").is_empty());
    }
}
