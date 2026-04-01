use korangar_networking::{CharacterServerLoginData, LoginServerLoginData, ShopItem, SupportedPacketVersion};
use ragnarok_packets::{
    AccountId, BuyOrSellOption, CharacterId, CharacterServerInformation, EntityId, EquipPosition, HotbarSlot, HotbarTab, HotkeyData,
    InventoryIndex, ShopId, SkillId, SkillLevel, SoldItemInformation, StatUpType, TilePosition, WorldPosition,
};

/// Commands from the main/input thread to the simulation thread requesting
/// network operations. The sim thread owns the NetworkingSystem and executes
/// these commands on its tick.
///
/// This replaces direct `self.sim.networking_system.foo()` calls from the
/// main thread, decoupling input handling from network I/O.
#[derive(Debug)]
pub enum NetworkCommand {
    // -- Player movement & combat --
    PlayerMove(WorldPosition),
    PlayerAttack(EntityId),
    /// Send continuous attack (action type 7). The server handles auto-attack
    /// natively and will keep attacking until the target dies or moves out of
    /// range.
    PlayerContinuousAttack(EntityId),
    PickUpItem(EntityId),

    // -- Skills --
    CastSkill {
        skill_id: SkillId,
        skill_level: SkillLevel,
        target_id: EntityId,
    },
    CastGroundSkill {
        skill_id: SkillId,
        skill_level: SkillLevel,
        target_position: TilePosition,
    },
    CastChannelingSkill {
        skill_id: SkillId,
        skill_level: SkillLevel,
        target_id: EntityId,
    },
    StopChannelingSkill(SkillId),

    // -- Inventory & Equipment --
    RequestItemEquip {
        item_index: InventoryIndex,
        equip_position: EquipPosition,
    },
    RequestItemUnequip(InventoryIndex),
    UseItem {
        index: InventoryIndex,
        account_id: ragnarok_packets::AccountId,
    },

    // -- Stats & Skills --
    RequestStatUp(StatUpType),
    LevelUpSkill(SkillId),

    // -- NPC Dialog --
    StartDialog(EntityId),
    NextDialog(EntityId),
    CloseDialog(EntityId),
    ChooseDialogOption {
        npc_id: EntityId,
        option: i8,
    },

    // -- Shop --
    SelectBuyOrSell {
        shop_id: ShopId,
        buy_or_sell: BuyOrSellOption,
    },
    PurchaseItems(Vec<ShopItem<u32>>),
    SellItems(Vec<SoldItemInformation>),
    CloseShop,

    // -- Social --
    AddFriend(String),
    RemoveFriend {
        account_id: AccountId,
        character_id: CharacterId,
    },
    AcceptFriendRequest {
        account_id: AccountId,
        character_id: CharacterId,
    },
    RejectFriendRequest {
        account_id: AccountId,
        character_id: CharacterId,
    },

    // -- Character management --
    RequestCharacterList,
    SelectCharacter(usize),
    CreateCharacter {
        slot: usize,
        name: String,
    },
    DeleteCharacter(CharacterId),
    SwitchCharacterSlot {
        origin_slot: usize,
        destination_slot: usize,
    },

    // -- Connection --
    ConnectToLoginServer {
        address: String,
        port: u16,
        username: String,
        password: String,
        version: SupportedPacketVersion,
    },
    DisconnectFromLoginServer,
    DisconnectFromCharacterServer,
    DisconnectFromMapServer,

    // -- System --
    MapLoaded,
    RequestClientTick,
    EntityDetails(EntityId),
    Respawn,
    LogOut,
    WarpToMap {
        map_name: String,
        position: TilePosition,
    },

    // -- Server connections --
    ConnectToCharacterServer {
        packet_version: SupportedPacketVersion,
        login_data: LoginServerLoginData,
        server: CharacterServerInformation,
    },
    ConnectToMapServer {
        packet_version: SupportedPacketVersion,
        login_server_login_data: LoginServerLoginData,
        character_server_login_data: CharacterServerLoginData,
    },

    // -- Chat --
    SendChatMessage {
        player_name: String,
        text: String,
    },

    // -- Hotbar --
    SetHotkeyData {
        tab: HotbarTab,
        slot: HotbarSlot,
        hotkey_data: HotkeyData,
    },
    SetHotkeyRowShift {
        tab: HotbarTab,
        rotate: u8,
    },

    // -- Debug --
    #[cfg(feature = "debug")]
    SendRawToMapServer(Vec<u8>),
}

/// Trait for sending network commands. The real implementation dispatches to
/// `NetworkingSystem`. Tests use `MockNetworkSender` to record commands for
/// verification.
pub trait NetworkSender {
    fn send(&mut self, command: NetworkCommand);
}

/// Test implementation that records all sent commands in order.
#[derive(Default)]
pub struct MockNetworkSender {
    pub commands: Vec<NetworkCommand>,
}

impl NetworkSender for MockNetworkSender {
    fn send(&mut self, command: NetworkCommand) {
        self.commands.push(command);
    }
}

impl MockNetworkSender {
    pub fn drain(&mut self) -> Vec<NetworkCommand> {
        std::mem::take(&mut self.commands)
    }
}
