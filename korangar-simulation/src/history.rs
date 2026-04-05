//! Debug-only simulation history recorder.
//!
//! Continuously records per-tick snapshots in a fixed-size ring buffer.
//! When triggered, dumps the entire buffer to a human-readable text file
//! for post-mortem debugging of position, movement, and map transition issues.

use std::collections::VecDeque;
use std::fmt::Write as FmtWrite;
use std::time::Instant;

use crate::entity_state::SimEntityState;
use crate::shared_state::PendingMapChange;

/// A snapshot of one simulation tick.
pub struct SimTickSnapshot {
    /// Tick sequence number (monotonically increasing).
    pub tick_index: u64,
    /// Client tick value at this point.
    pub client_tick: u32,
    /// Wall-clock time since the recorder was created.
    pub elapsed_secs: f64,
    /// Game commands received this tick (Debug-formatted summaries).
    pub commands: Vec<String>,
    /// Network events received this tick (Debug-formatted summaries).
    pub network_events: Vec<String>,
    /// Sim events produced this tick (Debug-formatted summaries).
    pub sim_events: Vec<String>,
    /// Full entity state snapshot.
    pub entity_states: Vec<SimEntityState>,
    /// Whether the sim was ready (map loaded).
    pub sim_ready: bool,
    /// Pending map change, if any.
    pub pending_map_change: Option<PendingMapChange>,
    /// Sim tick duration in microseconds.
    pub tick_duration_us: u32,
}

/// Ring buffer that records the last N seconds of simulation history.
pub struct SimHistoryRecorder {
    buffer: VecDeque<SimTickSnapshot>,
    capacity: usize,
    start_time: Instant,
    tick_counter: u64,
}

impl SimHistoryRecorder {
    /// Create a new recorder with capacity for `duration_secs` at `tick_rate` TPS.
    pub fn new(tick_rate: u32, duration_secs: u32) -> Self {
        let capacity = (tick_rate * duration_secs) as usize;
        Self {
            buffer: VecDeque::with_capacity(capacity),
            capacity,
            start_time: Instant::now(),
            tick_counter: 0,
        }
    }

    /// Record a tick snapshot. Oldest entries are dropped when the buffer is full.
    pub fn record(&mut self, snapshot: SimTickSnapshot) {
        if self.buffer.len() >= self.capacity {
            self.buffer.pop_front();
        }
        self.buffer.push_back(snapshot);
        self.tick_counter += 1;
    }

    /// Get the current tick counter (for building snapshots).
    pub fn tick_counter(&self) -> u64 {
        self.tick_counter
    }

    /// Get elapsed seconds since recorder creation.
    pub fn elapsed_secs(&self) -> f64 {
        self.start_time.elapsed().as_secs_f64()
    }

    /// Dump the entire buffer to a human-readable text file.
    /// Returns the file path on success.
    pub fn dump_to_file(&self) -> Result<String, std::io::Error> {
        let timestamp = chrono_free_timestamp();
        let filename = format!("sim_history_{}.txt", timestamp);

        let mut output = String::with_capacity(self.buffer.len() * 512);

        // Header
        writeln!(output, "╔══════════════════════════════════════════════════════════════╗").unwrap();
        writeln!(output, "║              SIMULATION HISTORY DUMP                         ║").unwrap();
        writeln!(output, "╚══════════════════════════════════════════════════════════════╝").unwrap();
        writeln!(output).unwrap();
        writeln!(output, "Dumped at:      tick counter {}", self.tick_counter).unwrap();
        writeln!(output, "Buffer size:    {} snapshots ({} capacity)", self.buffer.len(), self.capacity).unwrap();

        if let (Some(first), Some(last)) = (self.buffer.front(), self.buffer.back()) {
            writeln!(
                output,
                "Time range:     {:.3}s → {:.3}s ({:.3}s duration)",
                first.elapsed_secs,
                last.elapsed_secs,
                last.elapsed_secs - first.elapsed_secs
            )
            .unwrap();
            writeln!(
                output,
                "Tick range:     {} → {} (client tick {} → {})",
                first.tick_index, last.tick_index, first.client_tick, last.client_tick
            )
            .unwrap();
        }
        writeln!(output).unwrap();

        // Each tick
        for snapshot in &self.buffer {
            write_tick_snapshot(&mut output, snapshot);
        }

        std::fs::write(&filename, &output)?;
        Ok(filename)
    }
}

fn write_tick_snapshot(output: &mut String, snap: &SimTickSnapshot) {
    // Only write ticks that have something interesting (skip pure idle ticks
    // with no commands, events, or map changes to keep the file manageable).
    let has_commands = !snap.commands.is_empty();
    let has_network = !snap.network_events.is_empty();
    let has_sim_events = !snap.sim_events.is_empty();
    let has_map_change = snap.pending_map_change.is_some();

    // Find player entity (entity with lowest ID is typically the player,
    // but we'll show all entities anyway).
    let has_movement = snap.entity_states.iter().any(|e| !e.idle);

    let is_interesting = has_commands || has_network || has_sim_events || has_map_change || has_movement;

    // Always write a compact line; expand details for interesting ticks.
    if !is_interesting {
        return; // Skip completely idle ticks to keep output readable.
    }

    writeln!(
        output,
        "═══ Tick #{} | client_tick={} | t={:.3}s | {}μs | entities={} ═══",
        snap.tick_index,
        snap.client_tick,
        snap.elapsed_secs,
        snap.tick_duration_us,
        snap.entity_states.len(),
    )
    .unwrap();

    if !snap.sim_ready {
        writeln!(output, "  ⚠ SIM NOT READY").unwrap();
    }

    if let Some(map_change) = &snap.pending_map_change {
        writeln!(
            output,
            "  🗺 MAP CHANGE PENDING → \"{}\" at ({}, {})",
            map_change.map_name, map_change.position.x, map_change.position.y
        )
        .unwrap();
    }

    if has_commands {
        writeln!(output, "  ▶ Commands ({})", snap.commands.len()).unwrap();
        for cmd in &snap.commands {
            writeln!(output, "    {}", cmd).unwrap();
        }
    }

    if has_network {
        writeln!(output, "  ◀ Network Events ({})", snap.network_events.len()).unwrap();
        for evt in &snap.network_events {
            writeln!(output, "    {}", evt).unwrap();
        }
    }

    if has_sim_events {
        writeln!(output, "  ★ Sim Events ({})", snap.sim_events.len()).unwrap();
        for evt in &snap.sim_events {
            writeln!(output, "    {}", evt).unwrap();
        }
    }

    // Entity states — always show for interesting ticks.
    writeln!(output, "  Entities:").unwrap();
    for entity in &snap.entity_states {
        let movement_info = if let Some(interp) = &entity.movement_interpolation {
            format!(
                "MOVING from({:.1},{:.1},{:.1})→({:.1},{:.1},{:.1}) ticks {}→{}",
                interp.from_position.x,
                interp.from_position.y,
                interp.from_position.z,
                interp.to_position.x,
                interp.to_position.y,
                interp.to_position.z,
                interp.from_tick,
                interp.to_tick,
            )
        } else if entity.idle {
            "idle".to_string()
        } else {
            "active (no interp)".to_string()
        };

        let steps_info = entity
            .movement
            .as_ref()
            .map(|m| {
                let steps = m.steps();
                if steps.len() <= 4 {
                    format!(
                        " path=[{}]",
                        steps
                            .iter()
                            .map(|s| format!("({},{})@{}", s.arrival_position.x, s.arrival_position.y, s.arrival_timestamp))
                            .collect::<Vec<_>>()
                            .join("→")
                    )
                } else {
                    let first = &steps[0];
                    let last = steps.last().unwrap();
                    format!(
                        " path=[({},{})@{}→...{}steps...→({},{})@{}]",
                        first.arrival_position.x,
                        first.arrival_position.y,
                        first.arrival_timestamp,
                        steps.len(),
                        last.arrival_position.x,
                        last.arrival_position.y,
                        last.arrival_timestamp,
                    )
                }
            })
            .unwrap_or_default();

        let name = entity.details.as_deref().unwrap_or("?");
        writeln!(
            output,
            "    [{}] id={} job={} tile=({},{}) pos=({:.1},{:.1},{:.1}) dir={:?} hp={}/{} spd={} {}{}",
            name,
            entity.entity_id.0,
            entity.job_id.0,
            entity.tile_position.x,
            entity.tile_position.y,
            entity.position.x,
            entity.position.y,
            entity.position.z,
            entity.direction,
            entity.health_points,
            entity.maximum_health_points,
            entity.movement_speed,
            movement_info,
            steps_info,
        )
        .unwrap();
    }

    writeln!(output).unwrap();
}

/// Generate a timestamp string without depending on chrono crate.
/// Uses the system time formatted as seconds since epoch.
fn chrono_free_timestamp() -> String {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}", duration.as_secs())
}

/// Format a GameCommand into a concise human-readable summary.
/// GameCommand doesn't derive Debug (it contains Arc), so we do this manually.
pub fn summarize_game_command(cmd: &super::sim_thread::GameCommand) -> String {
    use super::sim_thread::GameCommand;
    match cmd {
        GameCommand::MapLoaded { .. } => "MapLoaded".to_string(),
        GameCommand::Tick(tick) => format!("Tick({})", tick.0),
        GameCommand::PlayerMoveRequest { destination } => {
            format!("PlayerMoveRequest(({},{}))", destination.x, destination.y)
        }
        GameCommand::PlayerInteractRequest { entity_id, auto_attack } => {
            format!("PlayerInteractRequest(entity={}, auto_attack={})", entity_id.0, auto_attack)
        }
        GameCommand::PickUpItemRequest { entity_id } => format!("PickUpItemRequest(entity={})", entity_id.0),
        GameCommand::Shutdown => "Shutdown".to_string(),
        GameCommand::SendMessage { player_name, text } => format!("SendMessage({}: {})", player_name, text),
        GameCommand::NextDialog(id) => format!("NextDialog({})", id.0),
        GameCommand::CloseDialog(id) => format!("CloseDialog({})", id.0),
        GameCommand::ChooseDialogOption { npc_id, option } => format!("ChooseDialogOption(npc={}, opt={})", npc_id.0, option),
        GameCommand::SelectBuyOrSell { shop_id, .. } => format!("SelectBuyOrSell(shop={:?})", shop_id),
        GameCommand::PurchaseItems(items) => format!("PurchaseItems({}items)", items.len()),
        GameCommand::SellItems(items) => format!("SellItems({}items)", items.len()),
        GameCommand::CloseShop => "CloseShop".to_string(),
        GameCommand::EquipItem { index, position } => format!("EquipItem(idx={:?}, pos={:?})", index, position),
        GameCommand::UnequipItem(idx) => format!("UnequipItem(idx={:?})", idx),
        GameCommand::UseItem(idx) => format!("UseItem(idx={:?})", idx),
        GameCommand::RequestSkillTargeting { skill_id, skill_level } => {
            format!("RequestSkillTargeting(skill={}, lv={})", skill_id.0, skill_level.0)
        }
        GameCommand::CastSkill {
            skill_id,
            skill_level,
            target_id,
        } => format!("CastSkill(skill={}, lv={}, target={})", skill_id.0, skill_level.0, target_id.0),
        GameCommand::CastGroundSkill {
            skill_id,
            skill_level,
            target_position,
        } => format!(
            "CastGroundSkill(skill={}, lv={}, pos=({},{}))",
            skill_id.0, skill_level.0, target_position.x, target_position.y
        ),
        GameCommand::CastChannelingSkill {
            skill_id,
            skill_level,
            target_id,
        } => format!(
            "CastChannelingSkill(skill={}, lv={}, target={})",
            skill_id.0, skill_level.0, target_id.0
        ),
        GameCommand::StopChannelingSkill(id) => format!("StopChannelingSkill({})", id.0),
        GameCommand::LevelUpSkill(id) => format!("LevelUpSkill({})", id.0),
        GameCommand::RequestStatUp(stat) => format!("RequestStatUp({:?})", stat),
        GameCommand::ActivateHotbarSlot { slot } => format!("ActivateHotbarSlot({})", slot.0),
        GameCommand::ResolveSkillTarget {
            target_entity,
            target_position,
        } => format!(
            "ResolveSkillTarget(entity={:?}, pos={:?})",
            target_entity.map(|e| e.0),
            target_position.map(|p| (p.x, p.y))
        ),
        GameCommand::SetHotkeyData { tab, slot, .. } => format!("SetHotkeyData(tab={:?}, slot={})", tab, slot.0),
        GameCommand::SetHotkeyRowShift { tab, rotate } => format!("SetHotkeyRowShift(tab={:?}, rotate={})", tab, rotate),
        GameCommand::StopHotbarSlot { slot } => format!("StopHotbarSlot({})", slot.0),
        GameCommand::AddFriend(name) => format!("AddFriend({})", name),
        GameCommand::RemoveFriend { account_id, character_id } => {
            format!("RemoveFriend(acc={:?}, char={:?})", account_id, character_id)
        }
        GameCommand::AcceptFriendRequest { account_id, character_id } => {
            format!("AcceptFriendRequest(acc={:?}, char={:?})", account_id, character_id)
        }
        GameCommand::RejectFriendRequest { account_id, character_id } => {
            format!("RejectFriendRequest(acc={:?}, char={:?})", account_id, character_id)
        }
        GameCommand::EntityDetails(id) => format!("EntityDetails({})", id.0),
        GameCommand::LogOut => "LogOut".to_string(),
        GameCommand::Respawn => "Respawn".to_string(),
        GameCommand::WarpToMap { map_name, position } => {
            format!("WarpToMap({}, ({},{}))", map_name, position.x, position.y)
        }
        #[cfg(feature = "debug")]
        GameCommand::SendRawToMapServer(bytes) => format!("SendRawToMapServer({}bytes)", bytes.len()),
        #[cfg(feature = "debug")]
        GameCommand::DumpSimHistory => "DumpSimHistory".to_string(),
    }
}
