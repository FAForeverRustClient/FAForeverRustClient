//! Repeatable Windows navigation benchmark. Run with
//! cargo test -j 2 --bin faf-gpui -- --ignored offline_tab_tour --nocapture
//! Measures dispatch through the first draw, excluding later downloads and display scanout.
//! Offline ports exercise the shell and empty vaults, not a signed-in data tour.
use super::{Shell, Switch, Tab};
use faf_domain::state::{AuthCommand, AuthStatus, ConnectionStatus, NavCommand};
use gpui_kit::*;
use std::prelude::rust_2021::test;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Samples(pub Vec<(Tab, Duration, Duration, Duration)>);
impl Global for Samples {}

fn resources(round: usize) {
    let sample = crate::resource_log::ProcessSample::take();
    if let (Some(ticks), Some(bytes)) = (sample.cpu_ticks, sample.working_set) {
        println!("resources {round} {ticks} {bytes}");
    }
}

async fn wait(cx: &mut AsyncApp, mut ready: impl FnMut(&mut App) -> bool) {
    for _ in 0..500 {
        if cx.update(&mut ready) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    panic!("timed out waiting for offline tab tour");
}

#[test]
#[ignore = "opens a desktop window and times six tabs over 30 rounds"]
fn offline_tab_tour() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            crate::text_scale::install(cx);
            crate::theme::Tokens::load("forgeDark").install(cx);
            crate::views::news::seed_tour(cx);
            let (core, runtime) = crate::core::start_with_ports(faf_app::infra::fake_ports, cx);
            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let (_, shell) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Shell::new(core.clone(), window, cx)),
            )
            .unwrap();
            cx.spawn(async move |cx| {
                let _runtime = runtime;
                wait(cx, |cx| {
                    core.read(cx)
                        .read(|s| s.session.status == ConnectionStatus::Connected)
                })
                .await;
                cx.update(|cx| {
                    core.read(cx)
                        .dispatch(AuthCommand::Login { remember: false })
                });
                wait(cx, |cx| {
                    shell.read(cx).signed_in
                        && core
                            .read(cx)
                            .read(|s| s.auth.status == AuthStatus::LoggedIn)
                })
                .await;
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                cx.update(|cx| cx.set_global(Samples::default()));
                let tabs = [
                    Tab::Chat,
                    Tab::Play,
                    Tab::Leaderboard,
                    Tab::Maps,
                    Tab::Replays,
                    Tab::News,
                ];
                resources(0);
                for round in 0..=30 {
                    for tab in tabs {
                        cx.update(|cx| {
                            shell.update(cx, |shell, cx| {
                                assert_ne!(shell.active, tab);
                                shell.switch_started = Some(Switch::new(tab));
                                shell.pending_pointer_focus = true;
                                core.read(cx).dispatch(NavCommand::Select { tab });
                            })
                        });
                        wait(cx, |cx| {
                            cx.global::<Samples>().0.last().is_some_and(|s| s.0 == tab)
                        })
                        .await;
                        cx.background_executor()
                            .timer(Duration::from_millis(if round == 0 { 500 } else { 100 }))
                            .await;
                    }
                    resources(round + 1);
                }
                cx.update(|cx| {
                    let samples = &cx.global::<Samples>().0;
                    for tab in tabs {
                        let values: Vec<_> = samples.iter().filter(|s| s.0 == tab).collect();
                        assert_eq!(values.len(), 31);
                        let mut times: Vec<_> = values[1..].iter().map(|s| s.3).collect();
                        times.sort_unstable();
                        println!(
                            "tour {tab:?} first={:?} median={:?} p95={:?} max={:?}",
                            values[0].3,
                            (times[14] + times[15]) / 2,
                            times[28],
                            times[29]
                        );
                        for (i, (_, active, render, draw)) in values.iter().enumerate() {
                            println!(
                                "sample {tab:?} {i} {} {} {}",
                                active.as_micros(),
                                render.as_micros(),
                                draw.as_micros()
                            );
                        }
                    }
                    cx.quit();
                });
            })
            .detach();
        });
}
