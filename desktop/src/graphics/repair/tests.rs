mod desk;

use super::*;
use desk::*;
use iced::Color;
use iced_renderer::{
    fallback::Renderer,
    graphics::{self, Compositor as _, compositor::Information, text::font_system},
    recover::{Standin, guarded},
};
use std::time::{Duration, Instant};

fn is_lost_and_comes_back(how: Frame) {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    assert!(desk.draws(&mut shown));
    desk.next([Frame::Fine, how]);
    assert!(desk.draws(&mut shown) && shown.device() == Some(1));
    assert!(
        !desk.draws(&mut shown) && shown.device().is_none(),
        "{how:?}"
    );
    // The new surface, the new renderer, and the frame drawn into it.
    assert!(desk.comes_back(&mut shown) < 20, "{how:?}");
    // Anything of the old one that was left would have given a card that is none.
    assert_eq!((desk.devices(), shown.device()), (2, Some(2)));
    assert_eq!(desk.whole.information().adapter, GEFORCE);
    assert!(desk.draws(&mut shown) && !guarded());
    let world = desk.world.lock().unwrap();
    // It can take the old card seconds to end, so all of it went on a thread of its own.
    assert_eq!(world.dropped, vec![Some("graphics".into()); 3]);
    assert_eq!(world.most, 1);
}
#[test]
fn a_window_draws_again_after_its_card_was_lost() {
    is_lost_and_comes_back(Frame::Gone);
    is_lost_and_comes_back(Frame::Breaks);
}
#[test]
#[ignore = "spoils the fonts of all tests for a moment, so the next one runs it by itself"]
fn a_card_is_lost_in_the_middle_of_a_text() {
    is_lost_and_comes_back(Frame::BreaksInText);
    assert!(font_system().read().is_ok());
}
#[test]
fn the_fonts_can_be_used_after_a_card_was_lost_in_the_middle_of_a_text() {
    let name = "graphics::repair::tests::a_card_is_lost_in_the_middle_of_a_text";
    let own = std::process::Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--ignored"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&own.stdout);
    assert!(own.status.success() && said.contains("1 passed"), "{said}");
}
#[test]
fn a_new_surface_waits_until_the_old_one_is_gone_and_the_window_goes_on() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.world.lock().unwrap().slow = Duration::from_millis(120);
    desk.next([Frame::Gone]);
    let start = Instant::now();
    assert!(desk.comes_back(&mut shown) > 5);
    assert!(start.elapsed() >= Duration::from_millis(120));
    assert_eq!(desk.world.lock().unwrap().most, 1);
    // One that never goes does not keep the window dark for ever.
    desk.world.lock().unwrap().slow = Duration::from_secs(3);
    desk.next([Frame::SurfaceOnly]);
    let start = Instant::now();
    desk.comes_back(&mut shown);
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(500) && took < Duration::from_millis(2800));
    desk.world.lock().unwrap().slow = Duration::ZERO;
}
#[test]
fn while_the_card_is_away_hakkinda_goes_on_to_name_it() {
    let blank = Standin::standin(&graphics::Settings::default());
    let backend = super::super::Backend::of(&iced::Renderer::Blank(blank));
    assert_eq!(backend, super::super::Backend::Wgpu);
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.next([Frame::Gone]);
    desk.world
        .lock()
        .unwrap()
        .cards
        .push_back(Err("no adapter"));
    assert!(!desk.draws(&mut shown));
    assert_eq!(desk.whole.information().adapter, GEFORCE);
    assert!(matches!(desk.whole.create_renderer(), Renderer::Blank(_)));
    let empty = desk.whole.screenshot(&mut shown.ink, &view(), Color::BLACK);
    assert_eq!(empty.len(), 8 * 8 * 4);
    desk.comes_back(&mut shown);
}
#[test]
fn a_driver_that_refuses_the_first_shader_starts_with_software_drawing() {
    for why in [
        "wgpu error: Validation Error\nIn Device::create_shader_module",
        "wgpu error: Validation Error\nIn Device::create_render_pipeline",
        "Parent device is lost",
    ] {
        WORLD.with(|w| w.borrow().lock().unwrap().startup = Some(why));
        let mut desk = Desk::on(WORLD.with(|w| w.borrow().clone()));
        assert_eq!(desk.whole.information().adapter, "CPU");
        assert!(desk.world.lock().unwrap().startup_handled);
        let mut shown = desk.opens();
        assert!(!desk.draws(&mut shown));
        assert!(desk.draws(&mut shown));
        assert!(!guarded());
    }
}
#[test]
fn an_unrelated_startup_panic_is_not_mistaken_for_a_driver_failure() {
    WORLD.with(|w| w.borrow().lock().unwrap().startup = Some("bad layout"));
    let result = std::panic::catch_unwind(|| Desk::on(WORLD.with(|w| w.borrow().clone())));
    assert!(result.is_err());
    assert!(!WORLD.with(|w| w.borrow().lock().unwrap().startup_handled));
    assert!(!guarded());
}
#[test]
fn a_window_without_a_card_is_left_as_it_is() {
    WORLD.with(|w| w.borrow().lock().unwrap().none = true);
    let mut desk = Desk::on(WORLD.with(|w| w.borrow().clone()));
    let mut shown = desk.opens();
    assert!(!desk.draws(&mut shown));
    assert!(desk.draws(&mut shown));
    assert_eq!(desk.whole.information().adapter, "CPU");
    let picture = desk.whole.screenshot(&mut shown.ink, &view(), Color::BLACK);
    assert_eq!(picture, [1]);
}
#[test]
fn a_card_that_is_away_is_asked_for_again_with_longer_and_longer_waits() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.next([Frame::Gone]);
    let away = [Err("no adapter"); 4];
    desk.world.lock().unwrap().cards.extend(away);
    desk.comes_back(&mut shown);
    let world = desk.world.lock().unwrap();
    let waits: Vec<_> = world.asked[1..].windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(waits.len(), 4);
    let ms = Duration::from_millis;
    for (wait, least) in waits.iter().zip([ms(20), ms(40), ms(60), ms(60)]) {
        assert!(*wait >= least && *wait < least + ms(800), "{waits:?}")
    }
    assert_eq!(world.devices, 2);
}
#[test]
fn a_driver_without_a_card_is_taken_only_when_the_card_does_not_come_back() {
    // The card is there again after a while, as when its driver was replaced.
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.next([Frame::Gone]);
    desk.world.lock().unwrap().cards.extend([Ok(WITHOUT); 2]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().adapter, GEFORCE);
    // It is gone for good.
    desk.next([Frame::Gone]);
    desk.world.lock().unwrap().cards.extend([Ok(WITHOUT); 20]);
    let start = Instant::now();
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().adapter, WITHOUT);
    assert!(start.elapsed() >= Duration::from_millis(150));
}
#[test]
fn a_card_that_does_not_come_back_as_before_is_reached_in_another_way() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.next([Frame::Gone]);
    desk.world.lock().unwrap().barred = true;
    desk.comes_back(&mut shown);
    let Information { adapter, backend } = desk.whole.information();
    assert_eq!((&*adapter, &*backend), (GEFORCE, OTHER));
    // The way that has been good so far is tried more than once before that.
    let asked = desk.world.lock().unwrap().asked.len();
    assert!((5..=8).contains(&asked), "{asked}");
    assert_eq!(shown.device(), Some(desk.devices()));
    // The first way is still barred the next time, and the time after that it is not.
    for (barred, way) in [(true, OTHER), (false, FIRST)] {
        desk.world.lock().unwrap().barred = barred;
        desk.next([Frame::Gone]);
        desk.comes_back(&mut shown);
        assert_eq!(desk.whole.information().backend, way);
    }
}
#[test]
fn a_way_to_the_card_that_gives_no_pictures_is_left_for_another_one() {
    // It can be built each time, and is silent or gone again before anything is drawn.
    let ms = Duration::from_millis;
    for (how, apart, devices) in [(Frame::Late, ms(40), 3), (Frame::Gone, ms(5000), 6)] {
        let mut desk = Desk::new();
        let mut shown = desk.opens();
        desk.whole.pace.apart = apart;
        desk.world.lock().unwrap().first = Some(how);
        desk.comes_back(&mut shown);
        assert_eq!(desk.whole.information().backend, OTHER, "{how:?}");
        assert_eq!(desk.devices(), devices, "{how:?}");
    }
}
#[test]
fn after_a_dark_screen_the_driver_can_still_change_if_the_first_frames_are_lost() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.whole.pace.apart = Duration::ZERO;
    desk.whole.pace.again = Duration::ZERO;
    // Three silent devices while the screen is off, then just one good frame.
    desk.next([Frame::Late; 9]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.devices(), 4);
    assert_eq!(desk.whole.information().backend, FIRST);
    // The original backend still builds, but no device on it can present.
    desk.world.lock().unwrap().first = Some(Frame::Gone);
    for _ in 0..100 {
        if desk.draws(&mut shown) || desk.devices() >= 12 {
            break;
        }
    }
    assert_eq!(desk.whole.information().backend, OTHER);
    assert!(desk.draws(&mut shown));
}
#[test]
fn losing_each_first_frame_does_not_restart_the_wait_for_the_same_adapter() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    assert!(desk.draws(&mut shown));
    heard();
    desk.whole.pace.apart = Duration::from_secs(5);
    let mut world = desk.world.lock().unwrap();
    world.first = Some(Frame::Gone);
    world.alternative = Some("Backup");
    drop(world);
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().adapter, "Backup");
    let events = heard();
    let mut repairs = events.iter().filter_map(|event| match event {
        Event::Repaired { took, tries, card } => Some((*took, *tries, card)),
        _ => None,
    });
    let (took, tries, card) = repairs.next().unwrap();
    assert_eq!(card, "Backup");
    assert!(took >= desk.whole.pace.same_card && tries >= 5);
    assert!(repairs.next().is_none());
    // A retry of the original adapter that loses its first frame must not
    // put the known working fallback back into the initial grace period.
    desk.whole.pace.same_card = Duration::from_secs(30);
    desk.next([Frame::Gone]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().adapter, "Backup");
    assert!(
        !heard()
            .iter()
            .any(|e| matches!(e, Event::Failed(why) if why.contains("only Backup")))
    );
}
#[test]
fn repeated_fallback_losses_never_overflow_the_next_adapter_check() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.whole.pace.same_card = Duration::ZERO;
    desk.whole.pace.again = Duration::ZERO;
    desk.whole.pace.apart = Duration::from_secs(60);
    // A driver can briefly create a device over and over but lose the first
    // frame each time. These failures must not double the delay indefinitely.
    desk.world.lock().unwrap().cards.extend([Ok(WITHOUT); 80]);
    desk.next([Frame::Gone; 80]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().adapter, WITHOUT);
    assert_eq!(desk.devices(), 81);
}
#[test]
fn outdated_is_normal_during_resize_but_a_stuck_surface_is_repaired() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    for _ in 0..5 {
        desk.next([Frame::Outdated; 2]);
        desk.comes_back(&mut shown);
    }
    for width in 9..15 {
        desk.whole.configure_surface(&mut shown.sheet, width, 8);
        desk.next([Frame::Outdated]);
        assert!(!desk.draws(&mut shown));
    }
    assert_eq!(desk.devices(), 1);
    desk.world.lock().unwrap().first = Some(Frame::Outdated);
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().backend, OTHER);
}
/// How often the picture was lost since the last look, and why.
fn broke() -> Vec<Why> {
    let why = |event| match event {
        Event::Broke(why) => Some(why),
        _ => None,
    };
    heard().into_iter().filter_map(why).collect()
}
#[test]
fn a_new_card_that_goes_before_its_first_picture_is_replaced_as_well() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    heard();
    // wgpu says nothing of a loss when something is made, only when it is used.
    desk.world.lock().unwrap().inks.extend([
        "wgpu error: Out of Memory",
        "In Texture::create_view:   Texture with 'x' label is invalid",
    ]);
    desk.next([Frame::Gone]);
    desk.comes_back(&mut shown);
    assert_eq!((desk.devices(), shown.device()), (4, Some(4)));
    assert_eq!(broke(), [Why::Lost, Why::Full, Why::Lost]);
    assert_eq!(desk.world.lock().unwrap().most, 1);
}
#[test]
fn a_window_that_opens_while_its_card_goes_draws_a_little_later() {
    let lost = "Error in Surface::configure:   Parent device is lost";
    for (sheets, inks) in [(1, 0), (0, 1), (1, 1), (0, 2)] {
        let mut desk = Desk::new();
        heard();
        let mut world = desk.world.lock().unwrap();
        world.sheets.extend(vec![lost; sheets]);
        world.inks.extend(vec![lost; inks]);
        drop(world);
        let mut shown = desk.opens();
        desk.comes_back(&mut shown);
        assert_eq!(shown.device(), Some(desk.devices()));
        assert!(!broke().contains(&Why::Panic) && !guarded());
    }
}
#[test]
fn a_card_that_comes_back_late_draws_again_without_a_new_start() {
    let ms = Duration::from_millis;
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.whole.pace.apart = ms(40);
    desk.next([Frame::Gone]);
    let away = |desk: &Desk, tries| {
        let mut world = desk.world.lock().unwrap();
        world.cards.clear();
        world.cards.extend(vec![Ok(WITHOUT); tries])
    };
    away(&desk, 100);
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().adapter, WITHOUT);
    // The same reason is told once, however often it was tried.
    let told = heard();
    assert!(
        matches!(&told[..], [Event::Broke(Why::Lost), Event::Failed(_), Event::Repaired { card, .. }] if card == WITHOUT),
        "{told:?}"
    );
    // It is looked for again after a while. It is still away, and nobody has to hear of that.
    let devices = desk.devices();
    let start = Instant::now();
    while desk.devices() == devices {
        desk.draws(&mut shown);
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(ms(1))
    }
    assert!(start.elapsed() >= ms(20));
    desk.comes_back(&mut shown);
    assert_eq!(desk.whole.information().adapter, WITHOUT);
    assert_eq!((desk.devices(), heard()), (devices + 1, vec![]));
    // The next look comes later and finds it.
    away(&desk, 0);
    let start = Instant::now();
    while desk.whole.information().adapter != GEFORCE {
        desk.draws(&mut shown);
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(ms(1))
    }
    assert!(start.elapsed() >= ms(60));
    desk.comes_back(&mut shown);
    assert!(matches!(&heard()[..], [Event::Repaired { card, .. }] if card == GEFORCE));
    // From here on all is as at the start.
    let devices = desk.devices();
    thread::sleep(ms(200));
    desk.pictures(&mut shown, 3);
    assert_eq!(desk.devices(), devices);
}
#[test]
fn frames_without_room_are_borne_for_a_while_and_a_dark_screen_costs_little() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    // Two in a row happen.
    desk.next([Frame::Late, Frame::Late, Frame::Fine]);
    assert!([false, false, true].map(|came| desk.draws(&mut shown) == came) == [true; 3]);
    assert_eq!(desk.devices(), 1);
    desk.next([Frame::Late; 3]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.devices(), 2);
    let room = desk.whole.pace.room;
    desk.pictures(&mut shown, room);
    // Nothing helps while the screen is off, so it is not tried with each frame.
    desk.next([Frame::Late; 300]);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        desk.draws(&mut shown);
        thread::sleep(Duration::from_millis(2))
    }
    assert_eq!(desk.devices(), 3);
}
#[test]
fn a_dark_screen_that_takes_the_first_pictures_is_left_alone_longer_and_longer() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    let ms = Duration::from_millis;
    let pace = &mut desk.whole.pace;
    (pace.apart, pace.again, pace.longest) = (ms(20), ms(1), ms(2));
    desk.world.lock().unwrap().dark = Some(2);
    let start = Instant::now();
    while start.elapsed() < ms(500) {
        desk.draws(&mut shown);
        thread::sleep(ms(1))
    }
    // At once, and then after 20, 40, 80, 160 and 320 milliseconds.
    let devices = desk.devices();
    assert!((3..=6).contains(&devices), "{devices}");
    // The user is back. The next silence is a new one.
    desk.world.lock().unwrap().dark = None;
    desk.comes_back(&mut shown);
    let room = desk.whole.pace.room;
    desk.pictures(&mut shown, room);
    let devices = desk.devices();
    desk.next([Frame::Late; 3]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.devices(), devices + 1);
}
#[test]
fn pictures_that_wait_a_second_each_are_a_silence_too() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.whole.pace.slow = SLOW;
    desk.next([Frame::Slow, Frame::Slow, Frame::Fine, Frame::Slow]);
    desk.pictures(&mut shown, 5);
    assert_eq!(desk.devices(), 1);
    heard();
    desk.next([Frame::Slow, Frame::Slow, Frame::Slow]);
    // The last of them was shown as well, but the window gets a new card behind it.
    assert_eq!([(); 3].map(|()| desk.draws(&mut shown)), [true; 3]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.devices(), 2);
    assert_eq!(heard()[0], Event::Broke(Why::Silent));
}
#[test]
fn a_surface_that_was_lost_alone_gets_a_new_one_of_the_same_card() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.next([Frame::SurfaceOnly]);
    assert!(!desk.draws(&mut shown));
    assert!(desk.draws(&mut shown));
    assert_eq!((desk.devices(), shown.device()), (1, Some(1)));
    // When that does not help, everything comes anew.
    desk.next([Frame::SurfaceOnly; 4]);
    desk.comes_back(&mut shown);
    assert_eq!(desk.devices(), 2);
    assert_eq!(desk.world.lock().unwrap().most, 1);
}
#[test]
fn a_card_that_goes_while_a_surface_is_replaced_leaves_nothing_behind() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.next([Frame::SurfaceOnly]);
    let lost = "Error in Surface::configure:   Parent device is lost";
    desk.world.lock().unwrap().sheets.push_back(lost);
    desk.comes_back(&mut shown);
    // With the old renderer still there it would have been a card that is none.
    assert_eq!(desk.whole.information().adapter, GEFORCE);
    assert_eq!((desk.devices(), shown.device()), (2, Some(2)));
}
#[test]
fn a_size_that_a_lost_card_cannot_take_is_repaired_with_the_next_frame() {
    let mut desk = Desk::new();
    let mut shown = desk.opens();
    desk.world.lock().unwrap().resize_breaks = true;
    desk.whole.configure_surface(&mut shown.sheet, 9, 9);
    // One that comes in between finds nothing to do.
    desk.whole.configure_surface(&mut shown.sheet, 7, 7);
    desk.comes_back(&mut shown);
    assert_eq!(desk.devices(), 2);
    let empty = desk.whole.screenshot(&mut shown.ink, &view(), Color::BLACK);
    assert_eq!(empty.len(), 8 * 8 * 4);
}
#[test]
fn another_window_gets_its_part_of_the_new_card_too() {
    let mut desk = Desk::new();
    let (mut one, mut two) = (desk.opens(), desk.opens());
    assert!(desk.draws(&mut one) && desk.draws(&mut two));
    desk.next([Frame::Gone]);
    // Both are asked to draw, and the card is there again once both have let go of it.
    let mut turns = 0;
    while !(desk.draws(&mut one) & desk.draws(&mut two)) {
        turns += 1;
        assert!(turns < 100);
        thread::sleep(Duration::from_millis(1))
    }
    // A try before that can have found a card that is none, and was not taken.
    assert!(one.device() > Some(1) && one.device() == two.device());
    assert_eq!(desk.whole.information().adapter, GEFORCE);
}
/// Breaks so often, each time after so many pictures. Gives the words of the program's end.
fn ends(desk: &mut Desk, how: Frame, times: u32, pictures: u32) -> Option<String> {
    let mut shown = desk.opens();
    let ends = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for _ in 0..times {
            desk.next([how]);
            desk.comes_back(&mut shown);
            desk.pictures(&mut shown, pictures - 1);
        }
    }));
    ends.err().map(|why| *why.downcast::<String>().unwrap())
}
#[test]
fn a_fault_of_the_program_is_not_repaired_for_ever() {
    let mut desk = Desk::new();
    let end = ends(&mut desk, Frame::Breaks, 10, 1).unwrap();
    assert!(end.contains("4 times in a row"), "{end}");
    assert_eq!(desk.devices(), 4);
    // The card can be what it hangs on, so the end does not have to wait for it either.
    let start = Instant::now();
    while !desk.world.lock().unwrap().parts.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(5), "it is still here");
        thread::sleep(Duration::from_millis(1))
    }
    let dropped = desk.world.lock().unwrap().dropped.clone();
    assert_eq!(dropped, vec![Some("graphics".into()); 4 * 3]);
}
#[test]
fn a_card_that_goes_again_and_again_does_not_end_the_program() {
    // As wgpu says it when the driver is reset, when what was made in between is empty, and when
    // another program has all of the memory.
    for (says, why) in [
        (
            "Error in Surface::present:   Parent device is lost",
            Why::Lost,
        ),
        (
            "Error in Buffer::get_mapped_range:   Buffer with 'x' label is invalid",
            Why::Lost,
        ),
        // A card that goes between two sizes of the window has not taken the second one.
        (
            "In Surface::get_current_texture_view:   Surface is not configured for presentation",
            Why::Lost,
        ),
        ("In Surface::configure:   Invalid surface", Why::Lost),
        (
            "In Surface::configure:   Failed to wait for GPU to come idle before reconfiguring",
            Why::Lost,
        ),
        ("wgpu error: Out of Memory", Why::Full),
        (
            "Error in Device::poll:   Not enough memory left.",
            Why::Full,
        ),
    ] {
        let mut desk = Desk::new();
        heard();
        assert_eq!(ends(&mut desk, Frame::Says(says), 7, 1), None, "{says}");
        assert_eq!(desk.devices(), 8);
        assert_eq!(broke(), [why; 7], "{says}");
    }
    // The drawing itself is all right when enough pictures came in between.
    let mut desk = Desk::new();
    let room = desk.whole.pace.room;
    assert_eq!(ends(&mut desk, Frame::Breaks, 7, room + 1), None);
}
#[test]
fn the_window_is_built_with_the_copies_in_vendor() {
    // With a new version of iced Cargo would leave them out, and say so only in passing.
    let lock = include_str!("../../../Cargo.lock");
    for name in ["iced_renderer", "wgpu-hal"] {
        let named = format!("name = \"{name}\"\n");
        let all: Vec<_> = lock.split("[[package]]").collect();
        let all: Vec<_> = all.iter().filter(|part| part.contains(&named)).collect();
        assert_eq!(all.len(), 1, "{name}");
        assert!(!all[0].contains("\nsource = "), "{name} is not the copy");
    }
}
#[test]
fn each_loss_is_put_into_words_of_the_user() {
    let took = Duration::from_millis(420);
    let back = Event::Repaired {
        took,
        tries: 1,
        card: GEFORCE.into(),
    };
    assert_eq!(
        words(&back),
        "görüntü geri geldi: 0,4 sn, 1. deneme, GeForce"
    );
    let long = Event::Failed(format!("a\n b {}", "c".repeat(400)));
    assert!(words(&long).starts_with("yeniden kurulamadı: a b c") && words(&long).len() < 260);
    for why in [Why::Lost, Why::Full, Why::Silent, Why::Panic] {
        assert!(words(&Event::Broke(why)).starts_with("görüntü koptu: "))
    }
    assert_eq!(told(0), None);
    // Not each of them was a driver that was reset.
    let words = told(2).unwrap();
    assert!(words.contains(" 2 kez ") && !words.contains("sürücü"));
    // Hakkında shows this one in the language of the user.
    crate::lang::choose(crate::lang::Language::English);
    let said = crate::lang::say(&words).into_owned();
    crate::lang::choose(crate::lang::Language::Turkish);
    assert!(said.contains(" 2 times "), "{said}");
}
