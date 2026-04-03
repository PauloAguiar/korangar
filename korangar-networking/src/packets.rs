use ragnarok_bytes::encoding::UTF_8;
use ragnarok_bytes::ByteWriter;
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::*;

use crate::items::ShopItem;

/// Packets the sim layer can send to the character server.
#[derive(Debug)]
pub enum CharacterServerPacket {
    RequestCharacterList,
    SelectCharacter(u8),
    CreateCharacter { slot: u8, name: String },
    DeleteCharacter(CharacterId),
    SwitchCharacterSlot { origin: u16, destination: u16 },
}

/// Packets the sim layer can send to the map server.
#[derive(Debug)]
pub enum MapServerPacket {
    // Movement & combat
    PlayerMove(WorldPosition),
    PlayerAttack(EntityId),
    PlayerContinuousAttack(EntityId),
    PickUpItem(EntityId),

    // Skills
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

    // Inventory
    EquipItem {
        item_index: InventoryIndex,
        equip_position: EquipPosition,
    },
    UnequipItem(InventoryIndex),
    UseItem {
        index: InventoryIndex,
        account_id: AccountId,
    },

    // Stats
    StatUp(StatUpType),
    LevelUpSkill(SkillId),

    // NPC dialog
    StartDialog(EntityId),
    NextDialog(EntityId),
    CloseDialog(EntityId),
    ChooseDialogOption {
        npc_id: EntityId,
        option: i8,
    },

    // Shop
    SelectBuyOrSell {
        shop_id: ShopId,
        buy_or_sell: BuyOrSellOption,
    },
    PurchaseItems(Vec<ShopItem<u32>>),
    SellItems(Vec<SoldItemInformation>),
    CloseShop,

    // Social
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

    // Chat
    SendChatMessage {
        player_name: String,
        text: String,
    },

    // Hotbar
    SetHotkeyData {
        tab: HotbarTab,
        slot: HotbarSlot,
        hotkey_data: HotkeyData,
    },
    SetHotkeyRowShift {
        tab: HotbarTab,
        rotate: u8,
    },

    // System
    MapLoaded,
    RequestClientTick,
    EntityDetails(EntityId),
    Respawn,
    LogOut,
    WarpToMap {
        map_name: String,
        position: TilePosition,
    },

    // Debug
    #[cfg(feature = "debug")]
    RawBytes(Vec<u8>),
}

fn serialize_with_callback<P: Packet + PacketExt>(packet: &P, callback: &impl PacketCallback) -> Vec<u8> {
    callback.outgoing_packet(packet);
    let mut byte_writer = ByteWriter::with_encoding(UTF_8);
    packet.packet_to_bytes(&mut byte_writer).unwrap();
    byte_writer.into_inner()
}

impl CharacterServerPacket {
    pub(crate) fn serialize(self, callback: &impl PacketCallback) -> Vec<u8> {
        match self {
            CharacterServerPacket::RequestCharacterList => {
                serialize_with_callback(&RequestCharacterListPacket::default(), callback)
            }
            CharacterServerPacket::SelectCharacter(slot) => {
                serialize_with_callback(&SelectCharacterPacket::new(slot), callback)
            }
            CharacterServerPacket::CreateCharacter { slot, name } => {
                serialize_with_callback(&CreateCharacterPacket::new(name, slot, 0, 0, JobId(0), Sex::Male), callback)
            }
            CharacterServerPacket::DeleteCharacter(id) => {
                serialize_with_callback(&DeleteCharacterPacket::new(id, "a@a.com".to_string()), callback)
            }
            CharacterServerPacket::SwitchCharacterSlot { origin, destination } => {
                serialize_with_callback(&SwitchCharacterSlotPacket::new(origin, destination), callback)
            }
        }
    }
}

impl MapServerPacket {
    pub(crate) fn serialize(self, callback: &impl PacketCallback) -> Vec<u8> {
        match self {
            MapServerPacket::PlayerMove(position) => {
                serialize_with_callback(&RequestPlayerMovePacket::new(position), callback)
            }
            MapServerPacket::PlayerAttack(id) => {
                serialize_with_callback(&RequestActionPacket::new(id, Action::Attack), callback)
            }
            MapServerPacket::PlayerContinuousAttack(id) => {
                serialize_with_callback(&RequestActionPacket::new(id, Action::ContinousAttack), callback)
            }
            MapServerPacket::PickUpItem(id) => serialize_with_callback(&ItemPickupRequestPacket::new(id), callback),
            MapServerPacket::CastSkill {
                skill_id,
                skill_level,
                target_id,
            } => serialize_with_callback(&UseSkillAtIdPacket::new(skill_level, skill_id, target_id), callback),
            MapServerPacket::CastGroundSkill {
                skill_id,
                skill_level,
                target_position,
            } => serialize_with_callback(&UseSkillOnGroundPacket::new(skill_level, skill_id, target_position), callback),
            MapServerPacket::CastChannelingSkill {
                skill_id,
                skill_level,
                target_id,
            } => serialize_with_callback(&StartUseSkillPacket::new(skill_id, skill_level, target_id), callback),
            MapServerPacket::StopChannelingSkill(id) => serialize_with_callback(&EndUseSkillPacket::new(id), callback),
            MapServerPacket::EquipItem {
                item_index,
                equip_position,
            } => serialize_with_callback(&RequestEquipItemPacket::new(item_index, equip_position), callback),
            MapServerPacket::UnequipItem(index) => {
                serialize_with_callback(&RequestUnequipItemPacket::new(index), callback)
            }
            MapServerPacket::UseItem { index, account_id } => {
                serialize_with_callback(&UseItemPacket::new(index, account_id), callback)
            }
            MapServerPacket::StatUp(stat) => serialize_with_callback(&RequestStatUpPacket::new(stat), callback),
            MapServerPacket::LevelUpSkill(id) => serialize_with_callback(&LevelUpSkillPacket::new(id), callback),
            MapServerPacket::StartDialog(id) => serialize_with_callback(&StartDialogPacket::new(id), callback),
            MapServerPacket::NextDialog(id) => serialize_with_callback(&NextDialogPacket::new(id), callback),
            MapServerPacket::CloseDialog(id) => serialize_with_callback(&CloseDialogPacket::new(id), callback),
            MapServerPacket::ChooseDialogOption { npc_id, option } => {
                serialize_with_callback(&ChooseDialogOptionPacket::new(npc_id, option), callback)
            }
            MapServerPacket::SelectBuyOrSell { shop_id, buy_or_sell } => {
                serialize_with_callback(&SelectBuyOrSellPacket::new(shop_id, buy_or_sell), callback)
            }
            MapServerPacket::PurchaseItems(items) => {
                let info = items
                    .into_iter()
                    .map(|item| BuyShopItemInformation {
                        item_id: item.item_id,
                        amount: item.metadata,
                    })
                    .collect();
                serialize_with_callback(&BuyShopItemsPacket::new(info), callback)
            }
            MapServerPacket::SellItems(items) => serialize_with_callback(&SellItemsPacket { items }, callback),
            MapServerPacket::CloseShop => serialize_with_callback(&CloseShopPacket::new(), callback),
            MapServerPacket::AddFriend(name) => serialize_with_callback(&AddFriendPacket::new(name), callback),
            MapServerPacket::RemoveFriend { account_id, character_id } => {
                serialize_with_callback(&RemoveFriendPacket::new(account_id, character_id), callback)
            }
            MapServerPacket::AcceptFriendRequest { account_id, character_id } => {
                serialize_with_callback(
                    &FriendRequestResponsePacket::new(account_id, character_id, FriendRequestResponse::Accept),
                    callback,
                )
            }
            MapServerPacket::RejectFriendRequest { account_id, character_id } => {
                serialize_with_callback(
                    &FriendRequestResponsePacket::new(account_id, character_id, FriendRequestResponse::Reject),
                    callback,
                )
            }
            MapServerPacket::SendChatMessage { player_name, text } => {
                serialize_with_callback(&GlobalMessagePacket::new(format!("{} : {}", player_name, text)), callback)
            }
            MapServerPacket::SetHotkeyData { tab, slot, hotkey_data } => {
                serialize_with_callback(&SetHotkeyData2Packet::new(tab, slot, hotkey_data), callback)
            }
            MapServerPacket::SetHotkeyRowShift { tab, rotate } => {
                serialize_with_callback(&HotkeyRowShiftPacket::new(tab, rotate), callback)
            }
            MapServerPacket::MapLoaded => serialize_with_callback(&MapLoadedPacket::default(), callback),
            MapServerPacket::RequestClientTick => {
                serialize_with_callback(&RequestServerTickPacket::new(ClientTick(100)), callback)
            }
            MapServerPacket::EntityDetails(id) => serialize_with_callback(&RequestDetailsPacket::new(id), callback),
            MapServerPacket::Respawn => {
                serialize_with_callback(&RestartPacket::new(RestartType::Respawn), callback)
            }
            MapServerPacket::LogOut => {
                serialize_with_callback(&RestartPacket::new(RestartType::Disconnect), callback)
            }
            MapServerPacket::WarpToMap { map_name, position } => {
                serialize_with_callback(&RequestWarpToMapPacket::new(map_name, position), callback)
            }
            #[cfg(feature = "debug")]
            MapServerPacket::RawBytes(bytes) => bytes,
        }
    }
}
