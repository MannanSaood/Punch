//! The screen of a phone on a computer: showing this one, and using another one.

use crate::work::{refusal, Answered, Run, THEIR_QUESTION};
use crate::{App, Ask, Error, Kind, Peer, Result, State};
use punch_core::devices::phone::{Hand, Input, Phase, PhoneRequest, Picture, Screen, Status, Wish};

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// What only the system can do. All of it may block, and runs on a thread that is
/// made for that.
pub trait Display: Send + Sync {
    /// Asks the person once more, in the words of the system, and then begins. An
    /// error means that it does not show anything. Call [`Screen::end`] when the
    /// person or the system has ended it.
    fn start(&self, who: &str, screen: Screen) -> anyhow::Result<()>;

    fn wish(&self, wish: &Wish) -> anyhow::Result<()>;

    /// Whether the person has allowed Punch to touch the screen.
    fn touches(&self) -> bool;

    /// Whether this phone can be typed on as well.
    fn types(&self) -> bool;

    /// Also while `start` still waits for the person. It may have ended already.
    fn stop(&self);
}

/// How often to look whether a question came or went.
const LOOK: Duration = Duration::from_millis(200);
/// What waits for the network, or for the system.
const WAITING: usize = 256;
/// That much of it is never for moves, which are late if they have to wait.
const RESERVE: usize = 192;

impl App {
    /// Ask a paired phone for its screen. `show` gets each picture, and returns
    /// once it is drawn. `play` gets the sound. **Only for the page of that.**
    pub async fn open_phone<F>(
        &self,
        device: &str,
        mut show: impl FnMut(Picture) -> F + Send + 'static,
        mut play: impl FnMut(Vec<u8>) + Send + 'static,
    ) -> Result<String>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let peer = Peer::from(&self.device(device).await?);
        let device = peer.id.clone();
        // A relay is too slow for pictures, and not meant for them.
        let context = self.context().with_direct_only(true);
        let work = move |run: Run| async move {
            let caller = run.caller().await?;
            let far = caller.phone(&device).await?;
            let (hands, todo) = mpsc::channel(WAITING);
            run.app
                .with_entry(&run.id, |entry| entry.phone = Some(hands));
            run.state(State::Running);
            let told = |now: Status| {
                run.update(|it| {
                    (it.paused, it.touches, it.types) = (now.paused, now.touches, now.types)
                });
            };
            let end = far.run(todo, &mut show, &mut play, told).await?;
            run.update(|it| (it.end, it.paused) = (Some(end), false));
            Ok(())
        };
        Ok(self.begin_with(context, Kind::Phone, Some(peer), None, work))
    }

    /// **Only for the page of that phone.**
    pub fn use_phone(&self, id: &str, hand: Hand) -> Result<()> {
        let entry = self.with_entry(id, |it| Some((it.phone.clone()?, it.context.clone())));
        let (hands, context) = entry.flatten().ok_or_else(Error::unknown)?;
        let moves = matches!(
            hand,
            Hand::Act(Input::Touch {
                phase: Phase::Move,
                ..
            })
        );
        if moves && hands.capacity() < RESERVE {
            return Ok(());
        }
        hands.try_send(hand).map_err(|error| {
            if matches!(error, mpsc::error::TrySendError::Full(_)) {
                // The phone takes nothing any more. Without an "up", a finger
                // would stay there.
                context.cancellation_token().cancel();
            }
            Error::unknown()
        })
    }

    /// Whether this screen goes to a computer or a TV, or is about to. Hold
    /// [`ONE`] from here until the next one is in the list.
    pub(crate) fn is_screen_taken(&self) -> bool {
        let list = self.list();
        let mut all = list.sessions.values().map(|it| &it.session);
        all.any(|it| matches!(it.kind, Kind::HostedPhone | Kind::Tv) && !it.state.is_over())
    }

    /// Before anybody is asked.
    pub(crate) async fn phone_wanted(&self, request: PhoneRequest) {
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let is_busy = self.is_screen_taken();
        let screen = self.0.options.screen.clone().filter(|_| !is_busy);
        let Some(screen) = screen else {
            drop(one);
            return request.turn_away().await;
        };
        let peer = Some(Peer::from(&request.device()));
        self.begin_with(self.context(), Kind::HostedPhone, peer, None, |run| {
            run.host_phone(request, screen)
        });
    }
}

/// The phone has only one screen to show.
pub(crate) static ONE: Mutex<()> = Mutex::new(());

type Stop = Arc<dyn Fn() + Send + Sync>;

/// Whatever happens, nothing is shown after the end.
pub(crate) struct Shown(Option<Stop>);

impl Shown {
    /// Lets the system ask the person, and begin. It takes as long as they think,
    /// unless `gone` comes first. Nothing is shown after an error.
    pub(crate) async fn begin<T: Send + 'static>(
        start: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
        stop: impl Fn() + Send + Sync + 'static,
        gone: impl Future<Output = anyhow::Error>,
    ) -> anyhow::Result<(T, Self)> {
        let stop: Stop = Arc::new(stop);
        let guard = Self(Some(Arc::clone(&stop)));
        let mut starting = tokio::task::spawn_blocking(start);
        let started = tokio::select! {
            started = &mut starting => started?,
            error = gone => Err(error),
        };
        match started {
            Ok(it) => Ok((it, guard)),
            Err(error) => {
                // It may be that it only begins after the first of these.
                while !starting.is_finished() {
                    let stop = Arc::clone(&stop);
                    let _ = tokio::task::spawn_blocking(move || stop()).await;
                    let _ = tokio::time::timeout(LOOK, &mut starting).await;
                }
                guard.end().await;
                Err(error)
            }
        }
    }

    /// The next one can only begin after that.
    pub(crate) async fn end(mut self) {
        if let Some(stop) = self.0.take() {
            let _ = tokio::task::spawn_blocking(move || stop()).await;
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        if let Some(stop) = self.0.take() {
            tokio::task::spawn_blocking(move || stop());
        }
    }
}

impl Run {
    async fn host_phone(
        self,
        request: PhoneRequest,
        screen: Arc<dyn Display>,
    ) -> anyhow::Result<()> {
        let ask = Ask::Phone {
            touches: screen.touches(),
            types: screen.types(),
        };
        match self.ask(ask, THEIR_QUESTION, request.gone()).await {
            Answered::Yes(_) => {}
            answered => {
                request.decline().await;
                return Err(refusal(&answered));
            }
        }
        let (pictures, shown) = Screen::new();
        let start = {
            let (screen, who) = (Arc::clone(&screen), request.device().name);
            move || screen.start(&who, pictures)
        };
        let stop = {
            let screen = Arc::clone(&screen);
            move || screen.stop()
        };
        let cancelled = self.context.cancellation_token();
        let gone = async {
            tokio::select! {
                () = request.gone() => anyhow::anyhow!("nobody waits for it any more"),
                () = cancelled.cancelled() => anyhow::anyhow!("it was stopped"),
            }
        };
        let guard = match Shown::begin(start, stop, gone).await {
            Ok(((), guard)) => guard,
            Err(error) => {
                tracing::debug!("the screen is not shown: {error:#}");
                request.decline().await;
                return Err(refusal(&Answered::No));
            }
        };
        self.state(State::Running);
        let (wishes, todo) = mpsc::channel(WAITING);
        let now = Status {
            paused: false,
            touches: screen.touches(),
            types: screen.types(),
        };
        let (tell, status) = watch::channel(now);
        let over = Arc::new(AtomicBool::new(false));
        let working = {
            let (app, over) = (self.app.clone(), Arc::clone(&over));
            let runtime = tokio::runtime::Handle::current();
            let is_asking = move || !app.list().questions.is_empty();
            tokio::task::spawn_blocking(move || {
                work(&*screen, todo, &tell, &runtime, is_asking, &over);
            })
        };
        let end = request.accept(&self.context, shown, wishes, status).await;
        over.store(true, Ordering::SeqCst);
        let _ = working.await;
        guard.end().await;
        let end = end?;
        self.update(|it| it.end = Some(end));
        Ok(())
    }
}

/// On a thread of its own. While Punch asks the person here something, no touch is
/// done: otherwise the other device could answer.
fn work(
    screen: &dyn Display,
    mut todo: mpsc::Receiver<Wish>,
    tell: &watch::Sender<Status>,
    runtime: &tokio::runtime::Handle,
    is_asking: impl Fn() -> bool,
    over: &AtomicBool,
) {
    // Where the finger is.
    let mut held: Option<(u16, u16)> = None;
    let mut looked = std::time::Instant::now();
    let do_it = |wish: &Wish| {
        if let Err(error) = screen.wish(wish) {
            tracing::debug!("the phone did not take something: {error:#}");
        }
    };
    let let_go = |held: &mut Option<(u16, u16)>| {
        if let Some((x, y)) = held.take() {
            let phase = Phase::Up;
            do_it(&Wish::Input(Input::Touch { phase, x, y }));
        }
    };
    loop {
        let next = async { tokio::time::timeout(LOOK, todo.recv()).await };
        let next = runtime.block_on(next);
        if over.load(Ordering::SeqCst) {
            break;
        }
        let paused = is_asking();
        let before = *tell.borrow();
        // Asking Android each time would be slow.
        let touches = match looked.elapsed() >= LOOK {
            true => {
                looked = std::time::Instant::now();
                screen.touches()
            }
            false => before.touches,
        };
        let now = Status {
            paused,
            touches,
            types: before.types,
        };
        tell.send_if_modified(|it| std::mem::replace(it, now) != now);
        if paused {
            let_go(&mut held);
        }
        let wish = match next {
            Ok(Some(wish)) => wish,
            Ok(None) => break,
            Err(_) => continue,
        };
        if let Wish::Input(input) = &wish {
            if paused {
                continue;
            }
            if let Input::Touch { phase, x, y } = input {
                // A finger that was lifted because of a question is not there.
                if held.is_none() && *phase != Phase::Down {
                    continue;
                }
                held = (*phase != Phase::Up).then_some((*x, *y));
            }
        }
        do_it(&wish);
    }
    let_go(&mut held);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake(Mutex<Vec<Wish>>);

    impl Display for Fake {
        fn start(&self, _: &str, _: Screen) -> anyhow::Result<()> {
            Ok(())
        }
        fn wish(&self, wish: &Wish) -> anyhow::Result<()> {
            self.0.lock().unwrap().push(wish.clone());
            Ok(())
        }
        fn touches(&self) -> bool {
            true
        }
        fn types(&self) -> bool {
            true
        }
        fn stop(&self) {}
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_touch_answers_a_question_and_no_finger_stays() {
        let screen = Arc::new(Fake::default());
        let asking = Arc::new(AtomicBool::new(false));
        let over = Arc::new(AtomicBool::new(false));
        let (wishes, todo) = mpsc::channel(16);
        let (tell, mut status) = watch::channel(Status::default());
        let runtime = tokio::runtime::Handle::current();
        let working = {
            let (screen, asking, over) = (screen.clone(), asking.clone(), over.clone());
            tokio::task::spawn_blocking(move || {
                let is_asking = || asking.load(Ordering::SeqCst);
                work(&*screen, todo, &tell, &runtime, is_asking, &over);
            })
        };
        let touch = |phase, x| Wish::Input(Input::Touch { phase, x, y: 0 });
        let count = || screen.0.lock().unwrap().len();
        let until = |wanted| async move {
            while count() < wanted {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        wishes.send(touch(Phase::Down, 1)).await.unwrap();
        wishes.send(touch(Phase::Move, 2)).await.unwrap();
        until(2).await;
        asking.store(true, Ordering::SeqCst);
        status.wait_for(|it| it.paused).await.unwrap();
        until(3).await;
        for phase in [Phase::Move, Phase::Up, Phase::Down] {
            wishes.send(touch(phase, 3)).await.unwrap();
        }
        // A question does not stop the pictures.
        wishes.send(Wish::Whole).await.unwrap();
        until(4).await;
        asking.store(false, Ordering::SeqCst);
        status.wait_for(|it| !it.paused).await.unwrap();
        wishes.send(touch(Phase::Move, 4)).await.unwrap();
        wishes.send(touch(Phase::Down, 5)).await.unwrap();
        until(5).await;
        drop(wishes);
        working.await.unwrap();
        let expected = [
            touch(Phase::Down, 1),
            touch(Phase::Move, 2),
            touch(Phase::Up, 2),
            Wish::Whole,
            touch(Phase::Down, 5),
            touch(Phase::Up, 5),
        ];
        assert_eq!(*screen.0.lock().unwrap(), expected);
    }
}
