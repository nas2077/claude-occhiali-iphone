//! What the phone plays, as the dashboard shows it. The phone reports it to the glasses itself
//! (`io_local_bt::ams`), Lens has no part in it, and it is told only while a dashboard asks for
//! it ([`crate::made::wants_music`]).

use io_local_bt::ams::NowPlaying;

struct Music {
    now: NowPlaying,
    /// Goes up with every change.
    count: u32,
}

// As the board is: one core, and tasks that take turns.
static mut MUSIC: Music = Music { now: NowPlaying::new(), count: 0 };

fn music() -> &'static Music {
    unsafe { &*core::ptr::addr_of!(MUSIC) }
}

/// Take what the phone plays now.
pub fn now_playing(now: &NowPlaying) {
    let music = unsafe { &mut *core::ptr::addr_of_mut!(MUSIC) };
    music.now.clone_from(now);
    music.count = music.count.wrapping_add(1);
}

/// What the phone plays or has paused, as it was last told. It may be nothing.
pub fn playing() -> &'static NowPlaying {
    &music().now
}

pub(crate) fn count() -> u32 {
    music().count
}
