//! Does on this computer what somebody at a paired device wants: the keys for
//! music and video, or the pointer and the keyboard.

use super::is_wayland;
use enigo::{Axis, Coordinate, Direction, Enigo, Keyboard, Mouse, Settings};
use punch_app::{Hands, TakeHands};
use punch_core::devices::remote::{Action, Button, Key, MediaKey};
use std::sync::Arc;

/// Nothing on Wayland: it lets no program do that, and what gets through the
/// part for older programs would reach only some of the windows.
pub fn take() -> Option<TakeHands> {
    if is_wayland() {
        return None;
    }
    Some(Arc::new(|| {
        let settings = Settings {
            // Otherwise the pointer stays on the first screen.
            windows_subject_to_mouse_speed_and_acceleration_level: true,
            ..Settings::default()
        };
        let enigo = Enigo::new(&settings)?;
        // At its end, it would sleep 20 ms for every movement that was quicker than
        // that, which adds up to minutes. What stays in memory is small.
        #[cfg(target_os = "macos")]
        let enigo = std::mem::ManuallyDrop::new(enigo);
        let mut enigo = enigo;
        let hands: Hands = Box::new(move |action| Ok(act(&mut enigo, action)?));
        Ok(hands)
    }))
}

fn act(enigo: &mut Enigo, action: &Action) -> enigo::InputResult<()> {
    match action {
        Action::Media { key } => enigo.key(media(*key), Direction::Click),
        Action::Move { x, y } => enigo.move_mouse((*x).into(), (*y).into(), Coordinate::Rel),
        Action::Scroll { x, y } => {
            for (lines, axis) in [(*x, Axis::Horizontal), (*y, Axis::Vertical)] {
                if lines != 0 {
                    enigo.scroll(lines.into(), axis)?;
                }
            }
            Ok(())
        }
        Action::Press { button } => enigo.button(pressed(*button), Direction::Press),
        Action::Release { button } => enigo.button(pressed(*button), Direction::Release),
        Action::Key { key } => enigo.key(named(*key), Direction::Click),
        Action::Type { text } => enigo.text(text),
    }
}

fn media(key: MediaKey) -> enigo::Key {
    match key {
        MediaKey::PlayPause => enigo::Key::MediaPlayPause,
        MediaKey::Next => enigo::Key::MediaNextTrack,
        MediaKey::Previous => enigo::Key::MediaPrevTrack,
        MediaKey::Louder => enigo::Key::VolumeUp,
        MediaKey::Quieter => enigo::Key::VolumeDown,
        MediaKey::Mute => enigo::Key::VolumeMute,
    }
}

fn pressed(button: Button) -> enigo::Button {
    match button {
        Button::Left => enigo::Button::Left,
        Button::Right => enigo::Button::Right,
        Button::Middle => enigo::Button::Middle,
    }
}

fn named(key: Key) -> enigo::Key {
    match key {
        Key::Enter => enigo::Key::Return,
        Key::Backspace => enigo::Key::Backspace,
        Key::Delete => enigo::Key::Delete,
        Key::Tab => enigo::Key::Tab,
        Key::Escape => enigo::Key::Escape,
        Key::Left => enigo::Key::LeftArrow,
        Key::Right => enigo::Key::RightArrow,
        Key::Up => enigo::Key::UpArrow,
        Key::Down => enigo::Key::DownArrow,
        Key::Home => enigo::Key::Home,
        Key::End => enigo::Key::End,
        Key::PageUp => enigo::Key::PageUp,
        Key::PageDown => enigo::Key::PageDown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only on GitHub: nobody wants a test to take the pointer away.
    #[test]
    fn the_pointer_goes_where_it_should() {
        let is_ready = cfg!(windows) || std::env::var_os("DISPLAY").is_some();
        if std::env::var_os("GITHUB_ACTIONS").is_none() || !is_ready || cfg!(target_os = "macos") {
            return;
        }
        let mut hands = take().expect("this is not Wayland")().unwrap();
        let eyes = Enigo::new(&Settings::default()).unwrap();
        // Away from all edges.
        for (x, y) in [(-5000, -5000), (200, 200)] {
            hands(&Action::Move { x, y }).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        let before = eyes.location().unwrap();
        hands(&Action::Move { x: 30, y: -20 }).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let after = eyes.location().unwrap();
        assert!(
            after.0 > before.0 && after.1 < before.1,
            "{before:?} {after:?}"
        );
        let key = MediaKey::Mute;
        for action in [
            Action::Scroll { x: 0, y: 1 },
            Action::Key { key: Key::Escape },
            Action::Type { text: "ü".into() },
            Action::Media { key },
            Action::Media { key },
        ] {
            hands(&action).unwrap();
        }
    }
}
