//! `Phone.kt`, which works without a window: Android starts Punch by itself
//! after a restart of the phone, if somebody wants to stay reachable. Tauri and
//! its plugins need an activity, so none of this goes through them.

use crate::pages;
use anyhow::Context;
use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString};
use jni::sys::{jboolean, jint, jlong};
use jni::{JNIEnv, JavaVM};
use punch_app::tv::{Film, Taken};
use punch_core::devices::phone::{Picture, Screen};
use serde::{de::DeserializeOwned, Serialize};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{self, unbounded_channel, UnboundedReceiver, UnboundedSender};
use zeroize::Zeroizing;

struct Kotlin {
    vm: JavaVM,
    class: GlobalRef,
}

static KOTLIN: OnceLock<Kotlin> = OnceLock::new();

/// Everything in this process runs on these, with and without a window.
pub fn threads() -> &'static Runtime {
    static THREADS: OnceLock<Runtime> = OnceLock::new();
    THREADS.get_or_init(|| {
        let threads = crate::threads();
        tauri::async_runtime::set(threads.handle().clone());
        threads
    })
}

/// Blocks. Never on the main thread of Android, which has to do some of it.
pub fn call<T: DeserializeOwned>(what: &str, with: impl Serialize) -> anyhow::Result<T> {
    #[derive(serde::Deserialize)]
    struct Said {
        #[serde(default)]
        value: serde_json::Value,
        error: Option<String>,
    }
    let kotlin = KOTLIN.get().context("Android has not started this app")?;
    // It can be a secret.
    let with = Zeroizing::new(serde_json::to_string(&with)?);
    let mut env = kotlin.vm.attach_current_thread()?;
    let said = env.with_local_frame(8, |env| -> anyhow::Result<String> {
        let what = env.new_string(what)?;
        let with = env.new_string(&*with)?;
        let types = "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;";
        let said = env.call_static_method(
            &kotlin.class,
            "call",
            types,
            &[(&what).into(), (&with).into()],
        )?;
        let said = JString::from(said.l()?);
        let said: String = env.get_string(&said)?.into();
        Ok(said)
    });
    if said.is_err() {
        // Otherwise the next call from this thread ends the process.
        let _ = env.exception_clear();
    }
    let said: Said = serde_json::from_str(&said?)?;
    if let Some(error) = said.error {
        anyhow::bail!(error);
    }
    Ok(serde_json::from_value(said.value)?)
}

/// The same for code that must not block.
pub async fn ask<T>(what: &'static str, with: impl Serialize) -> punch_app::Result<T>
where
    T: DeserializeOwned + Send + 'static,
{
    let with = serde_json::to_value(with).map_err(pages::other)?;
    let said = tokio::task::spawn_blocking(move || call(what, with)).await;
    said.map_err(pages::other)?.map_err(pages::other)
}

type Happened = (
    UnboundedSender<String>,
    Mutex<Option<UnboundedReceiver<String>>>,
);

static HAPPENED: LazyLock<Happened> = LazyLock::new(|| {
    let (tell, hear) = unbounded_channel();
    (tell, Mutex::new(Some(hear)))
});

/// What other apps say can be private, and nobody may ever take it from here. So
/// only a few wait.
type Notified = (mpsc::Sender<String>, Mutex<Option<mpsc::Receiver<String>>>);

static NOTIFIED: LazyLock<Notified> = LazyLock::new(|| {
    let (tell, hear) = mpsc::channel(20);
    (tell, Mutex::new(Some(hear)))
});

/// The notifications of other apps. Only once.
pub fn notified() -> Option<mpsc::Receiver<String>> {
    let mut hear = NOTIFIED.1.lock().unwrap_or_else(PoisonError::into_inner);
    hear.take()
}

/// What happens to the app, from the start of the process on. Only once.
pub fn events() -> Option<UnboundedReceiver<String>> {
    let mut hear = HAPPENED.1.lock().unwrap_or_else(PoisonError::into_inner);
    hear.take()
}

/// Whose context the libraries for the network find in `ndk_context`.
#[derive(Clone, Copy, PartialEq)]
enum Owner {
    Nobody,
    /// Set here, because there was no activity.
    Us,
    /// Set by tao for its first activity, and never again.
    Tao,
}

static OWNER: Mutex<Owner> = Mutex::new(Owner::Nobody);

/// `Phone.kt` calls this on the main thread, before anything else here: right
/// before each activity starts, and `alone` when Android started only a service.
#[no_mangle]
pub extern "system" fn Java_io_github_mannansaood_punch_Phone_begin<'a>(
    env: JNIEnv<'a>,
    class: JClass<'a>,
    context: JObject<'a>,
    alone: jboolean,
) {
    if let Err(error) = begin(&env, &class, &context, alone != 0) {
        tracing::error!("Punch cannot start: {error}");
    }
}

fn begin(
    env: &JNIEnv<'_>,
    class: &JClass<'_>,
    context: &JObject<'_>,
    alone: bool,
) -> jni::errors::Result<()> {
    if KOTLIN.get().is_none() {
        let (vm, class) = (env.get_java_vm()?, env.new_global_ref(class)?);
        let _ = KOTLIN.set(Kotlin { vm, class });
    }
    let mut owner = OWNER.lock().unwrap_or_else(PoisonError::into_inner);
    if alone && *owner == Owner::Nobody {
        let vm = env.get_java_vm()?.get_java_vm_pointer();
        // For as long as the process lives: other threads keep using it.
        let context = std::mem::ManuallyDrop::new(env.new_global_ref(context)?);
        // SAFETY: both stay valid, and nothing has set it before.
        unsafe { ndk_context::initialize_android_context(vm.cast(), context.as_raw().cast()) };
        *owner = Owner::Us;
    }
    if !alone {
        if *owner == Owner::Us {
            // tao ends the process if somebody else has set it, and sets it to
            // the same within the start of this activity. What asks for the
            // network in between uses public DNS servers, and does not learn the
            // names of the interfaces. `MainActivity.kt` keeps that moment short.
            // SAFETY: it was set above.
            unsafe { ndk_context::release_android_context() };
        }
        *owner = Owner::Tao;
    }
    drop(owner);
    if alone {
        crate::android::alone();
    }
    Ok(())
}

#[no_mangle]
pub extern "system" fn Java_io_github_mannansaood_punch_Phone_happened<'a>(
    mut env: JNIEnv<'a>,
    _: JClass<'a>,
    what: JString<'a>,
) {
    if let Ok(what) = env.get_string(&what) {
        let _ = HAPPENED.0.send(what.into());
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_mannansaood_punch_Phone_notified<'a>(
    mut env: JNIEnv<'a>,
    _: JClass<'a>,
    what: JString<'a>,
) {
    if let Ok(what) = env.get_string(&what) {
        let _ = NOTIFIED.0.try_send(what.into());
    }
}

/// Where this screen and what the phone plays goes, while somebody sees it.
pub static SCREEN: Mutex<Option<Sees>> = Mutex::new(None);

#[derive(Clone)]
pub enum Sees {
    Computer(Screen),
    Tv(Film),
}

#[no_mangle]
pub extern "system" fn Java_io_github_mannansaood_punch_Phone_sounded<'a>(
    env: JNIEnv<'a>,
    _: JClass<'a>,
    data: JByteArray<'a>,
    time: jlong,
) {
    let screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(data) = env.convert_byte_array(data) else {
        return;
    };
    // Late sound is worse than none.
    match &*screen {
        Some(Sees::Computer(screen)) => drop(screen.sounds.try_send(data)),
        Some(Sees::Tv(film)) => {
            let is_whole = true;
            let sound = Taken {
                is_whole,
                time,
                data,
            };
            drop(film.sounds.try_send(sound));
        }
        None => {}
    }
}

#[no_mangle]
pub extern "system" fn Java_io_github_mannansaood_punch_Phone_pictured<'a>(
    env: JNIEnv<'a>,
    _: JClass<'a>,
    data: JByteArray<'a>,
    whole: jboolean,
    width: jint,
    height: jint,
    time: jlong,
) {
    let mut wanted = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    if data.is_null() {
        match wanted.take() {
            Some(Sees::Computer(screen)) => screen.end(),
            Some(Sees::Tv(film)) => film.end(),
            None => {}
        }
        return;
    }
    let Some(screen) = wanted.clone() else {
        return;
    };
    drop(wanted);
    let is_whole = whole != 0;
    let size = (u16::try_from(width), u16::try_from(height));
    let (Ok(data), (Ok(width), Ok(height))) = (env.convert_byte_array(data), size) else {
        return;
    };
    // Nobody sees it any more if this fails, and `stop` comes soon.
    match screen {
        Sees::Computer(screen) => {
            let picture = Picture {
                is_whole,
                width,
                height,
                data,
            };
            drop(screen.pictures.blocking_send(picture));
        }
        Sees::Tv(film) => {
            let picture = Taken {
                is_whole,
                time,
                data,
            };
            drop(film.pictures.blocking_send(picture));
        }
    }
}
