use proc_macro2::{Ident, TokenStream};
use quote::quote;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Server,
    User(u8),
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Backup {
    Both(u8),
    Export(u8),
    Skip,
}

struct Field {
    name: Ident,
    kind: Ident,
    default: TokenStream,
    key: &'static str,
    scope: Scope,
    backup: Backup,
    validator: Option<TokenStream>,
    deprecated: Option<&'static str>,
}

macro_rules! settings {
    ($($name:ident: $kind:ident = $default:tt, $key:literal, $scope:ident $(($order:literal))?, $backup:ident $(($rank:literal))?
       $(validate($validator:expr))? $(deprecated($reason:literal))?;)*) => {
        pub(super) fn fields() -> Vec<Field> {
            vec![$(Field {
                name: quote::format_ident!("{}", stringify!($name)),
                kind: quote::format_ident!("{}", stringify!($kind)),
                default: quote!($default),
                key: $key,
                scope: Scope::$scope $(($order))?,
                backup: Backup::$backup $(($rank))?,
                validator: None$(.or(Some(quote!($validator))))?,
                deprecated: None$(.or(Some($reason)))?,
            }),*]
        }
    };
}

mod registry;

impl Field {
    fn user_order(&self) -> Option<u8> {
        match self.scope {
            Scope::User(index) => Some(index),
            _ => None,
        }
    }

    fn method(&self) -> String {
        self.name
            .to_string()
            .replace("_conversions", "_conversion_items")
    }

    fn conversion(&self) -> Option<TokenStream> {
        let name = &self.name;
        (self.kind == "Conversions").then(|| {
            let method = quote::format_ident!("{}", self.method());
            quote!(#method => #name,)
        })
    }

    fn graphql(&self, server: bool) -> TokenStream {
        let Self {
            name,
            kind,
            key,
            default,
            ..
        } = self;
        let moved = server && self.user_order().is_some();
        let reason = if moved {
            Some("Now per-user")
        } else {
            self.deprecated
        };
        let deprecated = reason.map(|reason| quote!(, deprecation = #reason));
        let method = self.method();
        let mut owned = quote!(#[graphql(owned)]);
        let (input, output, interface) = if kind == "Conversions" {
            owned = TokenStream::new();
            (
                quote!(Vec<SettingsDownloadConversionTypeInput>),
                quote!(Vec<SettingsDownloadConversionType>),
                "Vec<SettingsDownloadConversion>".to_owned(),
            )
        } else if kind == "Strings" {
            (
                quote!(Vec<String>),
                quote!(Vec<String>),
                "Vec<String>".to_owned(),
            )
        } else {
            (quote!(#kind), quote!(#kind), kind.to_string())
        };
        let interface = format!("Option<{interface}>");
        quote! {
            #name: #kind = #default, #key, #moved, #input, #output, [#owned], [#deprecated],
            field(name = #key, ty = #interface, method = #method #deprecated);
        }
    }

    fn backup(&self) -> TokenStream {
        let Self {
            name, kind, key, ..
        } = self;
        let restore = matches!(self.backup, Backup::Both(_));
        quote!(#name: #kind, #key, #restore;)
    }
}

fn runtime(fields: &[Field]) -> TokenStream {
    let user = fields.iter().filter(|f| f.user_order().is_some()).map(|f| {
        let Field {
            key,
            kind,
            default,
            validator,
            ..
        } = f;
        let check = validator
            .as_ref()
            .map_or_else(|| quote!(None), |v| quote!(Some(#v)));
        quote!(#key, #kind, #default, #check;)
    });
    let global = fields
        .iter()
        .filter(|f| f.user_order().is_none())
        .filter_map(|f| {
            let key = f.key;
            let check = f.validator.as_ref()?;
            Some(quote!(#key, #check;))
        });
    quote!(runtime_settings! { user { #(#user)* } global { #(#global)* } })
}

#[proc_macro]
pub fn settings(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let mut fields = registry::fields();
    let tokens = match input.to_string().as_str() {
        "graphql" => {
            let server = fields
                .iter()
                .filter(|f| f.scope != Scope::Hidden)
                .map(|f| f.graphql(true));
            let mut users: Vec<_> = fields.iter().filter(|f| f.user_order().is_some()).collect();
            users.sort_by_key(|f| f.user_order());
            let user = users.iter().map(|f| f.graphql(false));
            let user_conversions = users.iter().filter_map(|f| f.conversion());
            let server_conversions = fields
                .iter()
                .filter(|f| f.scope != Scope::Hidden)
                .filter_map(Field::conversion);
            quote! {
                graphql_settings! {
                    UserSettings, UserSettingsType, PartialUserSettingsType,
                    PartialUserSettingsTypeInput, partial_user_settings_to_map,
                    from_raw(raw: &std::collections::HashMap<String, String>), read_user;
                    [#(#user_conversions)*]
                    #(#user)*
                }
                graphql_settings! {
                    Settings, SettingsType, PartialSettingsType,
                    PartialSettingsTypeInput, partial_settings_to_map,
                    from_config(source: (Option<&ServerConfig>, UserSettingsType)), read_server;
                    [#(#server_conversions)*]
                    #(#server)*
                }
            }
        }
        "runtime" => runtime(&fields),
        projection @ ("user_backup" | "server_backup") => {
            let user = projection == "user_backup";
            fields.retain(|f| f.user_order().is_some() == user && f.backup != Backup::Skip);
            fields.sort_by_key(|f| match f.backup {
                Backup::Both(index) | Backup::Export(index) => index,
                Backup::Skip => 0,
            });
            let rows = fields.iter().map(Field::backup);
            quote!(backup_fields! { #(#rows)* })
        }
        _ => quote!(compile_error!("unknown settings projection");),
    };
    tokens.into()
}

#[test]
fn registry_keys_and_positions_are_unique() {
    let mut keys = std::collections::HashSet::new();
    let mut user_positions = std::collections::HashSet::new();
    let mut backup_positions = std::collections::HashSet::new();
    for field in registry::fields() {
        assert!(keys.insert(field.key), "{}", field.key);
        if let Some(index) = field.user_order() {
            assert!(user_positions.insert(index), "{}", field.key);
        }
        if let Backup::Both(index) | Backup::Export(index) = field.backup {
            assert!(
                backup_positions.insert((field.user_order().is_some(), index)),
                "{}",
                field.key
            );
        }
    }
}
