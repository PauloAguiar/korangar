use proc_macro::TokenStream as InterfaceTokenStream;
use quote::quote;
use syn::{Attribute, DataStruct, Generics, Ident};

use super::helper::byte_convertable_helper;
use crate::utils::{PacketSignature, get_unique_attribute};

/// Extract field metadata from a struct before the helper consumes it.
fn extract_field_metadata(data_struct: &DataStruct) -> Vec<(String, String, Option<usize>)> {
    let fields = match &data_struct.fields {
        syn::Fields::Named(named) => &named.named,
        syn::Fields::Unnamed(unnamed) => &unnamed.unnamed,
        syn::Fields::Unit => return Vec::new(),
    };

    fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let name = field
                .ident
                .as_ref()
                .map(|id| id.to_string())
                .unwrap_or_else(|| format!("_{i}"));

            let ty = &field.ty;
            let type_str = quote::quote!(#ty).to_string().replace(' ', "");

            // Extract #[length(N)] attribute if present.
            let length = field.attrs.iter().find_map(|attr| {
                if attr.path().is_ident("length") {
                    attr.parse_args::<syn::LitInt>()
                        .ok()
                        .and_then(|lit| lit.base10_parse::<usize>().ok())
                } else {
                    None
                }
            });

            (name, type_str, length)
        })
        .collect()
}

pub fn derive_packet_struct(
    data_struct: DataStruct,
    generics: Generics,
    mut attributes: Vec<Attribute>,
    name: Ident,
) -> InterfaceTokenStream {
    let (impl_generics, type_generics, where_clause) = generics.split_for_impl();

    let packet_signature = get_unique_attribute(&mut attributes, "header")
        .map(|attribute| attribute.parse_args::<PacketSignature>())
        .expect("packet needs to specify a signature")
        .expect("failed to parse packet header");
    let is_ping = get_unique_attribute(&mut attributes, "ping").is_some();
    let is_variable_length = get_unique_attribute(&mut attributes, "variable_length").is_some();

    let signature = packet_signature.signature;

    // Extract field metadata before byte_convertable_helper consumes the struct.
    let field_metadata = extract_field_metadata(&data_struct);

    let (new_implementation, from_bytes_implementations, implemented_fields, to_bytes_implementations, delimiter) =
        byte_convertable_helper(data_struct);

    let instanciate = match delimiter {
        proc_macro2::Delimiter::Brace => quote!(Self { #(#implemented_fields),* }),
        proc_macro2::Delimiter::Parenthesis => quote!(Self ( #(#implemented_fields),* )),
        _ => panic!(),
    };

    let insert_packet_length = is_variable_length.then_some(quote! {
        let __packet_length = ragnarok_bytes::ConversionResultExt::trace::<Self>(u16::from_bytes(byte_reader))?;
    });

    let final_to_bytes = match is_variable_length {
        _ if to_bytes_implementations.is_empty() => quote! {
            Ok(0)
        },
        true => {
            quote! {
                let start_position = byte_writer.len();
                let dummy_packet_length = 0u16;

                let written = byte_writer.write_counted(|writer| {
                    dummy_packet_length.to_bytes(writer)?;
                    #(#to_bytes_implementations)*
                    Ok(())
                })?;

                // We add 2 for the header bytes
                let packet_length = (written + 2) as u16;
                byte_writer.overwrite_at(start_position, packet_length.to_le_bytes())?;

                Ok(written)
            }
        }
        false => quote! {
            byte_writer.write_counted(|writer| {
                #(#to_bytes_implementations)*
                Ok(())
            })
        },
    };

    // Generate metadata for the packet-metadata feature.
    let name_str = name.to_string();
    let field_meta_entries: Vec<_> = field_metadata
        .iter()
        .map(|(fname, ftype, length)| {
            let length_token = match length {
                Some(n) => quote!(Some(#n)),
                None => quote!(None),
            };
            quote! {
                ragnarok_packets::PacketFieldMeta {
                    name: #fname,
                    field_type: #ftype,
                    length: #length_token,
                }
            }
        })
        .collect();

    let metadata_submission = quote! {
        #[cfg(feature = "packet-metadata")]
        inventory::submit!(ragnarok_packets::PacketMeta {
            name: #name_str,
            header: #signature,
            is_ping: #is_ping,
            variable_length: #is_variable_length,
            fields: &[#(#field_meta_entries),*],
        });
    };

    quote! {
        impl #impl_generics #name #type_generics #where_clause {
            #new_implementation
        }

        impl #impl_generics ragnarok_packets::Packet for #name #type_generics #where_clause {
            const IS_PING: bool = #is_ping;
            const HEADER: ragnarok_packets::PacketHeader = ragnarok_packets::PacketHeader(#signature);

            fn payload_from_bytes(byte_reader: &mut ragnarok_bytes::ByteReader) -> ragnarok_bytes::ConversionResult<Self> {
                let base_offset = byte_reader.get_offset();
                #insert_packet_length
                #(#from_bytes_implementations)*
                let packet = #instanciate;

                Ok(packet)
            }

            fn payload_to_bytes(&self, byte_writer: &mut ragnarok_bytes::ByteWriter) -> ragnarok_bytes::ConversionResult<usize> {
                #final_to_bytes
            }

            #[cfg(feature = "packet-to-state-element")]
            fn to_element<App: korangar_interface::application::Application>(
                self_path: impl rust_state::Path<App, Self>,
                name: String,
            ) -> Box<dyn korangar_interface::element::Element<App, LayoutInfo = ()>> {
                korangar_interface::element::ErasedElement::new(<Self as korangar_interface::element::StateElement<App>>::to_element(self_path, name))
            }
        }

        #metadata_submission
    }
    .into()
}
