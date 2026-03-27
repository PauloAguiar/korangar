use std::time::Instant;

use korangar_networking::{HotkeyState, NoMetadata, ShopItem};
use ragnarok_packets::{
    AccountId, BuyShopItemsResult, ClientTick, EntityId, EquipPosition, HotbarTab,
    InventoryIndex, ItemId, JobId, QuestEffectPacket, SellItemInformation, SellItemsResult,
    ShopId, TilePosition, UnitId,
};

/// UI-facing effects produced by the simulation thread.
///
/// Each variant carries only the data the main thread needs to update
/// the interface, spawn particles, load assets, etc. No raw
/// `NetworkEvent` crosses the thread boundary.
#[derive(Debug)]
pub enum UIEffect {
    // ── Map transitions ──────────────────────────────────────
    ChangeMap {
        map_name: String,
        position: TilePosition,
    },

    // ── Ground items (rendering) ─────────────────────────────
    AddGroundItem {
        entity_id: EntityId,
        item_id: ItemId,
        is_identified: bool,
        quantity: u16,
        position: TilePosition,
        x_offset: u8,
        y_offset: u8,
    },
    RemoveGroundItem {
        entity_id: EntityId,
    },

    // ── Damage / heal particles ──────────────────────────────
    DamageEffect {
        source_entity_id: EntityId,
        destination_entity_id: EntityId,
        damage_amount: Option<usize>,
        attack_duration: u32,
        is_critical: bool,
    },
    HealEffect {
        entity_id: EntityId,
        heal_amount: usize,
    },

    // ── Visual effects ───────────────────────────────────────
    VisualEffect {
        effect_path: &'static str,
        entity_id: EntityId,
    },
    AddQuestEffect {
        quest_effect: QuestEffectPacket,
    },
    RemoveQuestEffect {
        entity_id: EntityId,
    },
    AddSkillUnit {
        entity_id: EntityId,
        unit_id: UnitId,
        position: TilePosition,
    },
    RemoveSkillUnit {
        entity_id: EntityId,
    },

    // ── Dialog ────────────────────────────────────────────────
    OpenDialog {
        text: String,
        npc_id: EntityId,
    },
    AddNextButton {
        npc_id: EntityId,
    },
    AddCloseButton {
        npc_id: EntityId,
    },
    AddChoiceButtons {
        choices: Vec<String>,
        npc_id: EntityId,
    },

    // ── Shop ──────────────────────────────────────────────────
    OpenShop {
        items: Vec<ShopItem<NoMetadata>>,
    },
    AskBuyOrSell {
        shop_id: ShopId,
    },
    BuyingCompleted {
        result: BuyShopItemsResult,
    },
    SellItemList {
        items: Vec<SellItemInformation>,
    },
    SellingCompleted {
        result: SellItemsResult,
    },

    // ── Entity appearance changes (need model reload) ────────
    ChangeJob {
        account_id: AccountId,
        job_id: JobId,
    },
    ChangeHair {
        account_id: AccountId,
        hair_id: u32,
    },

    // ── Hotbar ────────────────────────────────────────────────
    SetHotkeyData {
        tab: HotbarTab,
        hotkeys: Vec<HotkeyState>,
    },

    // ── Inventory ─────────────────────────────────────────────
    SetInventory {
        items: Vec<korangar_networking::InventoryItem<NoMetadata>>,
    },
    InventoryItemAdded {
        item: korangar_networking::InventoryItem<NoMetadata>,
    },
    InventoryItemRemoved {
        index: InventoryIndex,
        amount: u16,
    },
    UpdateEquippedPosition {
        index: InventoryIndex,
        equipped_position: EquipPosition,
    },

    // ── Misc ──────────────────────────────────────────────────
    ResurrectPlayer {
        entity_id: EntityId,
    },
    FriendRequest {
        requestee: ragnarok_packets::Friend,
    },
    ItemObtained {
        item_id: ItemId,
        quantity: u16,
        is_identified: bool,
    },
    UpdateClientTick {
        client_tick: ClientTick,
        received_at: Instant,
    },
}
