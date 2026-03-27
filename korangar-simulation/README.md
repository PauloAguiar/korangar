# korangar-simulation

Game simulation crate for the Korangar Ragnarok Online client. Runs on a
dedicated thread, owns all game state, and communicates with the main
(rendering) thread exclusively through shared state behind RwLock.

## Architecture

```
┌─────────────────────┐         ┌──────────────────────┐
│     Main Thread     │         │   Simulation Thread   │
│  (rendering + UI)   │         │  (game state + logic) │
│                     │         │                       │
│  Polls shared state │◄───────►│  Writes shared state  │
│  each frame via     │ RwLock  │  on every tick from   │
│  generation counters│         │  network events       │
│                     │         │                       │
│  Sends commands ────┼────────►│  SimThreadCommand     │
│  (input, map load)  │  mpsc   │  (Network, MapReady,  │
│                     │         │   PickUp, Attack...)  │
└─────────────────────┘         └──────────────────────┘
```

### Shared state, not message passing

The main thread never receives events or notifications. Instead, the sim
thread writes all game state to `SharedGameState` and `SharedLobbyState`
(behind `RwLock`), and the main thread polls each frame:

- **Generation counters** (`u64`) — the main thread compares its
  `last_*_generation` with the current value. When they differ, it reads
  and processes the new data. Used for: inventory, hotbar, dialog, shop,
  stats, skills, friends, lobby state.

- **Flags** (`bool` / `Option<T>`) — the main thread reads and resets.
  Used for: `return_to_lobby`, `pending_map_change`, `player_resurrected`,
  `pending_friend_request`, `map_transition`.

- **Entity states** (`Vec<SimEntityState>`) — cloned every frame. The main
  thread diffs against its rendering entities to create, update, or remove
  them reactively. No entity lifecycle events needed.

- **SimEvents** (`Vec<SimEvent>`) — the only remaining event queue. Carries
  transient visual effects that have no persistent state: damage numbers,
  heal numbers, particle effects, ground items, skill units.

### Thread ownership

| Data | Owner | Main thread access |
|------|-------|--------------------|
| Entity positions, movement, pathfinding | Sim thread | Reads `entity_states` |
| Inventory, equipment | Sim thread | Polls `inventory_generation` |
| Stats, skills, stat costs | Sim thread | Polls `*_generation` |
| Friend list, chat messages | Sim thread | Polls `friend_list_generation`, `chat_messages.len()` |
| Dialog state (NPC text, buttons) | Sim thread | Polls `dialog_generation` |
| Shop state (buy/sell/result) | Sim thread | Polls `shop_generation` |
| Hotbar slots | Sim thread | Polls `hotbar_generation` |
| Lobby state (login, server, chars) | Sim thread | Polls `lobby_generation` |
| Map collision data | Sim thread | Sent via `SetCollisionData` command |
| Rendering entities, GPU resources | Main thread | Not shared |
| Camera, particles, effects | Main thread | Not shared |

## Module overview

```
korangar-simulation/src/
├── lib.rs                 # Crate root, explicit re-exports
├── orchestrator.rs        # SimOrchestrator: Lobby/Map mode switching
├── lobby_handler.rs       # Login → server → character selection state machine
├── map_handler.rs         # Map event processing (entities, inventory, dialog, shop)
├── simulation_state.rs    # SimulationState: tick loop, commands, entity updates
├── entity_state.rs        # SimEntityState, SimMovement, movement interpolation
├── shared_state.rs        # SharedGameState, SharedLobbyState, generation counters
├── sim_thread.rs          # Thread spawn, SimThreadHandle, SimThreadCommand
├── sim_event.rs           # SimEvent enum (10 transient visual events only)
├── network_command.rs     # NetworkCommand enum, NetworkSender trait, MockNetworkSender
├── collision.rs           # MapCollisionData (walkability + height lookup)
├── pathing.rs             # A* pathfinding, line-of-sight
├── game_timer.rs          # Client tick computation
└── tests.rs               # 174 deterministic tests
```

### SimOrchestrator

Top-level mode switching between `Lobby` and `Map`:

```
SimMode::Lobby(LobbyState)  ──CharacterSelected──►  SimMode::Map(SimulationState)
SimMode::Map(SimulationState) ──LoggedOut/Disconnect──►  SimMode::Lobby(LobbyState)
```

In **Lobby** mode, the orchestrator delegates to `lobby_handler.rs` which
implements a state machine: `Disconnected → LoginServer → CharacterServer`.
All transitions bump `lobby_generation` so the main thread detects changes.

In **Map** mode, the orchestrator delegates to `SimulationState.tick()`
which processes commands, network events, and runs entity simulation.

### Map event processing

Network events are routed through `map_handler.rs` in priority order:

1. **Session events** (LoggedOut, Disconnect, ChangeMap) — clear state, set flags
2. **State events** (inventory, stats, skills, friends, dialog, shop, hotbar) — write to `SharedGameState`, bump generation
3. **Entity events** (AddEntity, EntityMove, PlayerMove, AttackFailed) — require collision data for pathfinding
4. **Visual events** (DamageEffect, HealEffect, etc.) — pushed as `SimEvent`

Events in groups 1-2 are processed regardless of collision data availability.
Entity events in group 3 require collision data; if unavailable (during map
load), `AddEntity` creates the entity with a placeholder position that is
corrected when collision data arrives. Movement events without collision
data are dropped (the server resends after MapLoaded).

### Entity lifecycle

Entities are fully reactive. The main thread compares `entity_states` from
shared state against its rendering entities each frame:

- **New entity ID** → create rendering entity (load sprites, animations)
- **Existing entity** → update position, health, details, appearance
- **Missing entity ID** → remove rendering entity
- **`disappearing` set** → play death/vanish animation, remove next frame
- **`picking_up_item` set** → play pickup animation for one frame
- **`job_id` or `head` changed** → reload sprites and animations

No entity lifecycle notifications are needed.

## Testing

174 deterministic tests covering:

- **Lobby state machine**: login, server selection, character management, error handling, reconnect
- **Map event handling**: entity lifecycle, inventory, stats, skills, friends, dialog, shop
- **Entity simulation**: movement, pathfinding, buffered actions, combat
- **Map load boundary**: collision data arrival, position correction, map transitions
- **Shared state persistence**: generation counters, data survives reads
- **Thread safety**: Send + Sync proofs, cross-thread collision data

All tests use `MockNetworkSender` and run without GPU, network, or timing
dependencies. See `TEST_COVERAGE.md` for the complete test inventory.

## Design principles

1. **Sim thread is the single source of truth** for all game state. The main
   thread never modifies game state directly.

2. **No notification queues** for state changes. The main thread detects
   changes via generation counters, same pattern for all data types.

3. **SimEvents only for transient visuals** — damage numbers, particles,
   ground items. Everything with persistent state uses shared state.

4. **Reactive rendering** — the main thread creates/removes rendering
   objects based on what it observes in shared state, not from explicit
   create/remove events.

5. **Commands are the only input** — user actions flow as
   `SimThreadCommand::Network(NetworkCommand)` through the command channel.
   The sim thread translates them to server packets.
