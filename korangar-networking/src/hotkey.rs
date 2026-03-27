use ragnarok_packets::HotkeyData;

#[derive(Debug, Clone)]
pub enum HotkeyState {
    Bound(HotkeyData),
    Unbound,
}
