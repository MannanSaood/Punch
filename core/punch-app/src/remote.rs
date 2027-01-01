//! Controlling another computer, and letting one control this one: the keys for
//! music and video, or the pointer and the keyboard.

use crate::work::Run;
use crate::{App, Error, Kind, Peer, Result, State};
use punch_core::devices::remote::{Action, MediaKey};
use punch_core::OperationContext;
use std::sync::Arc;
use tokio::sync::mpsc;

/// Does what a person at another device does, as if it happened here.
pub type Hands = Box<dyn FnMut(&Action) -> anyhow::Result<()>>;
/// Makes them. It and they run on a thread of their own, and may block. An error
/// says that this computer does not let Punch do that.
pub type TakeHands = Arc<dyn Fn() -> anyhow::Result<Hands> + Send + Sync>;

/// What waits for the network. A page sends the pointer about 60 times a second.
const WAITING: usize = 64;

impl App {
    /// Use the keys for media of a paired computer, with [`App::press_media`].
    /// Nobody there is asked.
    pub async fn open_media(&self, device: &str) -> Result<String> {
        let peer = Peer::from(&self.device(device).await?);
        Ok(self.control(self.context(), Kind::Media, peer))
    }

    /// Ask a paired computer for its pointer and its keyboard. **Only for the
    /// page of that.**
    pub async fn open_pointer(&self, device: &str) -> Result<String> {
        let peer = Peer::from(&self.device(device).await?);
        let context = match self.take_relay(&peer.id, Kind::Pointer) {
            true => OperationContext::default().with_direct_only(false),
            false => self.context(),
        };
        Ok(self.control(context, Kind::Pointer, peer))
    }

    fn control(&self, context: OperationContext, kind: Kind, peer: Peer) -> String {
        let device = peer.id.clone();
        let pointer = kind == Kind::Pointer;
        let again = pointer.then_some(crate::Again::Page);
        let work = move |run: Run| async move {
            let (hands, actions) = mpsc::channel(WAITING);
            // The page sends the first key as soon as it hears of the connection.
            // Nothing for the pointer goes there from before the yes.
            let takes = |run: &Run| {
                run.app
                    .with_entry(&run.id, |entry| entry.hands = Some(hands.clone()));
            };
            if !pointer {
                takes(&run);
            }
            let caller = run.caller().await?;
            let unlock = run.app.0.options.unlock.clone();
            let remote = caller.control(&device, pointer, unlock).await?;
            takes(&run);
            drop(hands);
            run.state(State::Running);
            let paused = |paused| run.update(|it| it.paused = paused);
            let end = remote.run(actions, paused).await?;
            run.update(|it| (it.end, it.paused) = (Some(end), false));
            Ok(())
        };
        self.begin_with(context, kind, Some(peer), again, work)
    }

    pub fn press_media(&self, id: &str, key: MediaKey) -> Result<()> {
        self.act_as(Kind::Media, id, Action::Media { key })
    }

    /// **Only for the page of that pointer.**
    pub fn act(&self, id: &str, action: Action) -> Result<()> {
        self.act_as(Kind::Pointer, id, action)
    }

    fn act_as(&self, kind: Kind, id: &str, action: Action) -> Result<()> {
        let hands = self.with_entry(id, |it| match it.session.kind == kind {
            true => it.hands.clone(),
            false => None,
        });
        let hands = hands.flatten().ok_or_else(Error::unknown)?;
        // What does not fit is late anyway, except for letting go of a button.
        match hands.try_send(action) {
            Err(mpsc::error::TrySendError::Full(action @ Action::Release { .. })) => {
                tokio::spawn(async move { hands.send(action).await });
                Ok(())
            }
            Err(mpsc::error::TrySendError::Closed(_)) => Err(Error::unknown()),
            _ => Ok(()),
        }
    }
}

/// This computer is the one that is controlled.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod hosting {
    use super::*;
    use crate::work::{refusal, Answered, THEIR_QUESTION};
    use crate::{Ask, Code};
    use punch_core::devices::controlled::ControlRequest;
    use punch_core::devices::remote::Button;
    use punch_core::devices::terminal::End;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;
    use tokio::sync::{oneshot, watch};

    /// How often to look whether a question came or went.
    const LOOK: Duration = Duration::from_millis(200);
    /// How long to try to let go of a button, for example while the computer is
    /// locked and takes nothing from a program.
    const LET_GO: Duration = Duration::from_secs(60);
    /// What is done in one go. Nothing stops it in the middle.
    const LETTERS: usize = 8;
    const LINES: i16 = 5;

    impl App {
        /// Before anybody is asked.
        pub(crate) async fn controlled(&self, request: ControlRequest) {
            let busy = request.is_pointer() && self.is_controlled();
            let Some(take) = self.0.options.control.clone().filter(|_| !busy) else {
                return request.turn_away().await;
            };
            // Nobody should say yes to something that does not work.
            let works = tokio::task::spawn_blocking(move || take().map(drop)).await;
            if let Ok(Err(error)) | Err(error) = works.map_err(anyhow::Error::from) {
                tracing::warn!("another device cannot control this computer: {error:#}");
                return request.turn_away().await;
            }
            if request.is_pointer() {
                // Another device may have asked meanwhile.
                static ONE: Mutex<()> = Mutex::new(());
                let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
                if !self.is_controlled() {
                    let peer = Some(Peer::from(&request.device()));
                    self.begin_with(self.context(), Kind::HostedPointer, peer, None, |run| {
                        run.host_pointer(request)
                    });
                    return;
                }
                drop(one);
                return request.turn_away().await;
            }
            // A device has one of these. A new one takes the place of the old one,
            // which may be a connection that is gone.
            let context = OperationContext::default();
            let old = crate::lock(&self.0.media).insert(request.device().id, context.clone());
            if let Some(old) = old {
                old.cancellation_token().cancel();
            }
            if let Err(error) = self.obey(request, &context).await {
                tracing::debug!("the keys for media ended: {error:#}");
            }
        }

        fn is_controlled(&self) -> bool {
            self.list()
                .sessions
                .values()
                .any(|it| it.session.kind == Kind::HostedPointer && !it.session.state.is_over())
        }

        fn has_question(&self) -> bool {
            !self.list().questions.is_empty()
        }

        /// Do what the other device wants until it ends.
        async fn obey(
            &self,
            request: ControlRequest,
            context: &OperationContext,
        ) -> anyhow::Result<End> {
            let take = self.0.options.control.clone();
            let take = take.ok_or_else(Error::unknown)?;
            let (actions, todo) = mpsc::channel(16);
            let (pause, paused) = watch::channel(false);
            // Also if this future is dropped, nothing is done after the end.
            let over = Over(Arc::new(AtomicBool::new(false)));
            let (app, is_over) = (self.clone(), Arc::clone(&over.0));
            let runtime = tokio::runtime::Handle::current();
            let (finished, nothing_more) = oneshot::channel();
            tokio::task::spawn_blocking(move || {
                let mut hands = match take() {
                    Ok(hands) => hands,
                    Err(error) => {
                        tracing::warn!("this computer could not be controlled: {error:#}");
                        return;
                    }
                };
                let is_asking = || app.has_question();
                let mut held = work(&mut hands, todo, &pause, &runtime, is_asking, &is_over);
                // Nobody waits for what comes now. It can take long.
                let _ = finished.send(());
                let end = std::time::Instant::now() + LET_GO;
                while !held.is_empty() && std::time::Instant::now() < end {
                    std::thread::sleep(LOOK);
                    let_go(&mut hands, &mut held);
                }
            });
            let end = request.accept(context, actions, paused).await;
            drop(over);
            let _ = nothing_more.await;
            end
        }
    }

    impl Run {
        async fn host_pointer(self, request: ControlRequest) -> anyhow::Result<()> {
            let settings = self.app.devices().await?.settings()?;
            let ask = Ask::Pointer {
                unlocked: request.is_unlocked(),
                administrator: request.is_administrator(),
                idle_minutes: settings.idle_minutes,
                max_minutes: settings.max_minutes,
            };
            match self.ask(ask, THEIR_QUESTION, request.gone()).await {
                Answered::Yes(_) => {}
                answered => {
                    request.decline().await;
                    return Err(refusal(&answered));
                }
            }
            self.state(State::Running);
            let end = self.app.obey(request, &self.context).await?;
            self.update(|it| it.end = Some(end));
            match end {
                End::Failed => {
                    let message = "This computer does not let Punch move the pointer.";
                    Err(Error::new(Code::Other, message).into())
                }
                _ => Ok(()),
            }
        }
    }

    struct Over(Arc<AtomicBool>);

    impl Drop for Over {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// On a thread of its own. While Punch asks the person here something, all of
    /// it is dropped: otherwise the other device could answer. Returns the buttons
    /// that could not be let go.
    fn work(
        hands: &mut Hands,
        mut todo: mpsc::Receiver<Action>,
        pause: &watch::Sender<bool>,
        runtime: &tokio::runtime::Handle,
        is_asking: impl Fn() -> bool,
        over: &AtomicBool,
    ) -> Vec<Button> {
        let mut held: Vec<Button> = vec![];
        // Pressed there no longer, but this computer did not take it.
        let mut stuck: Vec<Button> = vec![];
        loop {
            let next = async { tokio::time::timeout(LOOK, todo.recv()).await };
            let next = runtime.block_on(next);
            // What still waits after the end is not done.
            let is_over = || over.load(Ordering::SeqCst) || todo.is_closed();
            if is_over() {
                break;
            }
            let asking = is_asking();
            pause.send_if_modified(|it| std::mem::replace(it, asking) != asking);
            if asking {
                stuck.append(&mut held);
            }
            let_go(hands, &mut stuck);
            let action = match next {
                Ok(Some(action)) => action,
                Ok(None) => break,
                Err(_) => continue,
            };
            if asking {
                continue;
            }
            match &action {
                Action::Press { button } if !held.contains(button) => held.push(*button),
                // Pressed twice, or never.
                Action::Press { .. } => continue,
                Action::Release { button } if !held.contains(button) => continue,
                Action::Release { button } => held.retain(|it| it != button),
                _ => {}
            }
            for part in parts(action) {
                if is_over() || is_asking() {
                    break;
                }
                // A locked computer takes nothing, and later it does again.
                if let Err(error) = hands(&part) {
                    tracing::debug!("this computer did not take something: {error:#}");
                    if let Action::Release { button } = part {
                        stuck.push(button);
                    }
                    break;
                }
            }
        }
        held.append(&mut stuck);
        let_go(hands, &mut held);
        held
    }

    /// Long text and long ways are done bit by bit, so that they can be stopped.
    fn parts(action: Action) -> Vec<Action> {
        match action {
            Action::Type { text } => {
                let letters: Vec<char> = text.chars().collect();
                let part = |it: &[char]| Action::Type {
                    text: it.iter().collect(),
                };
                letters.chunks(LETTERS).map(part).collect()
            }
            Action::Scroll { mut x, mut y } => {
                let mut all = vec![];
                while (x, y) != (0, 0) {
                    let (now_x, now_y) = (x.clamp(-LINES, LINES), y.clamp(-LINES, LINES));
                    all.push(Action::Scroll { x: now_x, y: now_y });
                    (x, y) = (x - now_x, y - now_y);
                }
                all
            }
            one => vec![one],
        }
    }

    /// Nobody should find a computer with a button that is still pressed. What
    /// the computer does not take stays in the list.
    fn let_go(hands: &mut Hands, held: &mut Vec<Button>) {
        held.retain(|button| hands(&Action::Release { button: *button }).is_err());
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::Mutex;

        #[tokio::test(flavor = "multi_thread")]
        async fn nothing_is_done_while_a_person_is_asked_and_buttons_are_let_go() {
            let done = Arc::new(Mutex::new(vec![]));
            let asking = Arc::new(AtomicBool::new(false));
            let over = Arc::new(AtomicBool::new(false));
            let (actions, todo) = mpsc::channel(16);
            let (pause, mut paused) = watch::channel(false);
            let runtime = tokio::runtime::Handle::current();
            let working = {
                let (done, asking, over) = (done.clone(), asking.clone(), over.clone());
                tokio::task::spawn_blocking(move || {
                    let mut hands: Hands = Box::new(move |action| {
                        done.lock().unwrap().push(action.clone());
                        Ok(())
                    });
                    let is_asking = || asking.load(Ordering::SeqCst);
                    work(&mut hands, todo, &pause, &runtime, is_asking, &over)
                })
            };
            let button = Button::Left;
            let (press, release) = (Action::Press { button }, Action::Release { button });
            let moved = Action::Move { x: 1, y: 1 };
            actions.send(press.clone()).await.unwrap();
            while done.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            // Without anything else from there, the button is let go.
            asking.store(true, Ordering::SeqCst);
            paused.wait_for(|it| *it).await.unwrap();
            for action in [&moved, &press, &release] {
                actions.send(action.clone()).await.unwrap();
            }
            while actions.capacity() < actions.max_capacity() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(LOOK).await;
            asking.store(false, Ordering::SeqCst);
            paused.wait_for(|it| !*it).await.unwrap();
            actions.send(press.clone()).await.unwrap();
            while done.lock().unwrap().len() < 3 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            // After the end, nothing that still waits is done.
            over.store(true, Ordering::SeqCst);
            let _ = actions.send(moved).await;
            assert!(working.await.unwrap().is_empty());
            let expected = [&press, &release, &press, &release].map(Action::clone);
            assert_eq!(*done.lock().unwrap(), expected);
        }

        /// The screen of a locked computer, for example.
        #[tokio::test(flavor = "multi_thread")]
        async fn what_a_computer_does_not_take_ends_nothing_and_is_let_go_later() {
            let done = Arc::new(Mutex::new(vec![]));
            let locked = Arc::new(AtomicBool::new(false));
            let (actions, todo) = mpsc::channel(16);
            let runtime = tokio::runtime::Handle::current();
            let working = {
                let (done, locked) = (done.clone(), locked.clone());
                tokio::task::spawn_blocking(move || {
                    let mut hands: Hands = Box::new(move |action| {
                        anyhow::ensure!(!locked.load(Ordering::SeqCst), "locked");
                        done.lock().unwrap().push(action.clone());
                        Ok(())
                    });
                    let over = AtomicBool::new(false);
                    let pause = watch::Sender::new(false);
                    work(&mut hands, todo, &pause, &runtime, || false, &over)
                })
            };
            let count = || done.lock().unwrap().len();
            let button = Button::Left;
            actions.send(Action::Press { button }).await.unwrap();
            while count() < 1 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            locked.store(true, Ordering::SeqCst);
            for action in [Action::Move { x: 1, y: 1 }, Action::Release { button }] {
                actions.send(action).await.unwrap();
            }
            tokio::time::sleep(LOOK).await;
            locked.store(false, Ordering::SeqCst);
            let text = "a".repeat(LETTERS + 1);
            actions.send(Action::Type { text }).await.unwrap();
            while count() < 4 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(done.lock().unwrap()[1], Action::Release { button });
            drop(actions);
            assert!(working.await.unwrap().is_empty());
        }

        #[test]
        fn long_ways_are_done_bit_by_bit() {
            let all = parts(Action::Scroll { x: -2, y: 12 });
            let way = |it: &Action| match it {
                Action::Scroll { x, y } => (*x, *y),
                _ => panic!("{it:?}"),
            };
            let ways: Vec<_> = all.iter().map(way).collect();
            assert_eq!(ways, [(-2, 5), (0, 5), (0, 2)]);
        }
    }
}
