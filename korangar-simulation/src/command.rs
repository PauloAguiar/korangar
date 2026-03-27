use std::sync::Arc;

use ragnarok_packets::{
    AccountId, CharacterId, CharacterServerInformation, EntityId, HotbarSlot, SkillId, TilePosition,
};

use crate::collision::MapCollisionData;

/// Commands sent from the input layer (and sometimes the interface layer) to
/// the simulation thread via an `mpsc` channel.
///
/// Connection commands are handled by the connection state machine.
/// Map commands are handled by the map simulation (only valid when playing).
///
/// Events that are purely UI concerns (ToggleMenuWindow, ZoomCamera,
/// RotateCamera, etc.) are NOT simulation commands -- they stay handled
/// directly by the interface layer.
pub enum SimulationCommand {
    // -- Connection state machine commands --
    /// Initiate login to the server.
    LogIn {
        username: String,
        password: String,
        // TODO: service_id/packet_version when login settings are migrated
    },

    /// Select a character server from the list.
    SelectServer {
        server: CharacterServerInformation,
    },

    /// Select a character by slot index to enter the game.
    SelectCharacter {
        slot: usize,
    },

    /// Create a new character in the given slot.
    CreateCharacter {
        slot: usize,
        name: String,
    },

    /// Delete a character.
    DeleteCharacter {
        character_id: CharacterId,
    },

    /// Move a character between slots.
    SwitchCharacterSlot {
        origin: usize,
        destination: usize,
    },

    /// Log out from the map server back to character selection.
    LogOut,

    /// Log out from character server back to login.
    LogOutCharacter,

    // -- Map simulation commands (only valid when playing) --
    /// Move the player to a tile.
    PlayerMove {
        destination: TilePosition,
    },

    /// Interact with an entity (NPC, monster, warp).
    PlayerInteract {
        entity_id: EntityId,
    },

    /// Pick up a ground item.
    PickUpItem {
        entity_id: EntityId,
    },

    /// Respawn after death.
    Respawn,

    /// Send a chat message.
    SendMessage {
        text: String,
    },

    // -- Dialog --
    /// Advance to the next dialog page.
    NextDialog {
        npc_id: EntityId,
    },

    /// Close the dialog.
    CloseDialog {
        npc_id: EntityId,
    },

    /// Choose a dialog option.
    ChooseDialogOption {
        npc_id: EntityId,
        option: i8,
    },

    // -- Skills --
    /// Cast a skill from the hotbar.
    CastSkill {
        slot: HotbarSlot,
    },

    /// Stop casting a skill.
    StopSkill {
        slot: HotbarSlot,
    },

    /// Spend skill points to level up a skill.
    DistributePointsForSkill {
        skill_id: SkillId,
    },

    /// Level up multiple skills at once.
    LevelUpSkills {
        skill_ids: Vec<SkillId>,
    },

    // -- Stats --
    /// Spend stat points to increase a stat.
    // TODO: StatUp { stat_type: ... } when stat types are defined

    // -- Social --
    /// Add a friend by character name.
    AddFriend {
        character_name: String,
    },

    /// Remove a friend.
    RemoveFriend {
        account_id: AccountId,
        character_id: CharacterId,
    },

    /// Reject a pending friend request.
    RejectFriendRequest {
        account_id: AccountId,
        character_id: CharacterId,
    },

    /// Accept a pending friend request.
    AcceptFriendRequest {
        account_id: AccountId,
        character_id: CharacterId,
    },

    // -- Shop --
    /// Close the current shop.
    CloseShop,

    // TODO: BuyItems, SellItems when item types are migrated
    // TODO: MoveItem, MoveSkill when inventory/skill types are migrated

    // -- Resource delivery (from async loader via interface) --
    /// Map collision data loaded, ready for pathfinding.
    MapCollisionDataLoaded {
        map_name: String,
        collision_data: Arc<MapCollisionData>,
    },

    // TODO: AnimationDataLoaded when AnimationData type is migrated

    /// Request entity details (triggered by picker hover).
    RequestEntityDetails {
        entity_id: EntityId,
    },

    /// Debug: warp to a specific map and position.
    #[cfg(feature = "debug")]
    WarpToMap {
        map_name: String,
        position: TilePosition,
    },
}
