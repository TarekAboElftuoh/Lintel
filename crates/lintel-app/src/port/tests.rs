use super::*;

fn up(link: u32, channel: Channel) -> PortEvent {
    PortEvent::LinkUp { link, channel }
}

fn down(link: u32, channel: Channel) -> PortEvent {
    PortEvent::LinkDown { link, channel }
}

#[test]
fn severed_only_when_the_last_link_of_a_channel_drops() {
    let mut model = UiModel {
        state: State::Active,
        ..Default::default()
    };
    model.apply(up(1, Channel::Wifi));
    model.apply(up(2, Channel::Usb));
    // Re-keying: the new link opens before the old one closes.
    model.apply(up(3, Channel::Wifi));
    model.apply(down(1, Channel::Wifi));
    assert_eq!(model.state, State::Active);
    model.apply(down(3, Channel::Wifi));
    assert_eq!(model.state, State::Degraded);
    model.apply(down(2, Channel::Usb));
    assert_eq!(model.state, State::Stalled);
    model.apply(up(4, Channel::Usb));
    assert_eq!(model.state, State::Degraded);
}

#[test]
fn an_idle_link_loss_is_not_severed_and_progress_is_not_done() {
    let mut model = UiModel::default();
    model.apply(up(1, Channel::Wifi));
    model.apply(down(1, Channel::Wifi));
    assert!(!model.routes[0].severed);
    model.apply(PortEvent::Progress { done: 5, total: 5 });
    assert_eq!(model.state, State::Idle);
    model.apply(PortEvent::TransferFailed { code: 2 });
    assert_eq!(model.state, State::Idle);
}

#[test]
fn paused_counts_as_stalled_even_with_a_route_down() {
    let model = UiModel {
        state: State::Degraded,
        paused: true,
        ..Default::default()
    };
    assert_eq!(model.shown_state(), State::Stalled);
    let idle = UiModel {
        paused: true,
        ..Default::default()
    };
    assert_eq!(idle.shown_state(), State::Idle);
}
