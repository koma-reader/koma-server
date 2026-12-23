macro_rules! graphql_enum_deprecation {
    () => {
        async_graphql::registry::Deprecation::NoDeprecated
    };
    ($reason:literal) => {
        async_graphql::registry::Deprecation::Deprecated {
            reason: ::std::option::Option::Some(::std::string::ToString::to_string($reason)),
        }
    };
}

macro_rules! graphql_enum {
    (
        pub enum $name:ident {
            $($variant:ident => $value:literal $(deprecated $reason:literal)?),* $(,)?
        }
    ) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant),*
        }

        impl async_graphql::resolver_utils::EnumType for $name {
            fn items() -> &'static [async_graphql::resolver_utils::EnumItem<$name>] {
                &[$(async_graphql::resolver_utils::EnumItem {
                    name: $value,
                    value: $name::$variant,
                }),*]
            }
        }

        impl async_graphql::InputType for $name {
            type RawValueType = Self;

            fn type_name() -> ::std::borrow::Cow<'static, ::std::primitive::str> {
                ::std::borrow::Cow::Borrowed(::std::stringify!($name))
            }

            fn create_type_info(
                registry: &mut async_graphql::registry::Registry,
            ) -> ::std::string::String {
                registry.create_input_type::<Self, _>(
                    async_graphql::registry::MetaTypeId::Enum,
                    |_| async_graphql::registry::MetaType::Enum {
                        name: ::std::stringify!($name).to_string(),
                        description: ::std::option::Option::None,
                        enum_values: {
                            let mut values = async_graphql::indexmap::IndexMap::new();
                            $(
                                values.insert(
                                    $value.to_string(),
                                    async_graphql::registry::MetaEnumValue {
                                        name: $value.to_string(),
                                        description: ::std::option::Option::None,
                                        deprecation: graphql_enum_deprecation!($($reason)?),
                                        visible: ::std::option::Option::None,
                                        inaccessible: false,
                                        tags: ::std::vec::Vec::new(),
                                        directive_invocations: ::std::vec::Vec::new(),
                                    },
                                );
                            )*
                            values
                        },
                        visible: ::std::option::Option::None,
                        inaccessible: false,
                        tags: ::std::vec::Vec::new(),
                        rust_typename: ::std::option::Option::Some(::std::any::type_name::<Self>()),
                        directive_invocations: ::std::vec::Vec::new(),
                        requires_scopes: ::std::vec::Vec::new(),
                    },
                )
            }

            fn parse(
                value: ::std::option::Option<async_graphql::Value>,
            ) -> async_graphql::InputValueResult<Self> {
                async_graphql::resolver_utils::parse_enum(value.unwrap_or_default())
            }

            fn to_value(&self) -> async_graphql::Value {
                async_graphql::resolver_utils::enum_value(*self)
            }

            fn as_raw_value(&self) -> ::std::option::Option<&Self> {
                ::std::option::Option::Some(self)
            }
        }

        impl async_graphql::OutputType for $name {
            fn type_name() -> ::std::borrow::Cow<'static, ::std::primitive::str> {
                <Self as async_graphql::InputType>::type_name()
            }

            fn create_type_info(
                registry: &mut async_graphql::registry::Registry,
            ) -> ::std::string::String {
                <Self as async_graphql::InputType>::create_type_info(registry)
            }

            async fn resolve(
                &self,
                _context: &async_graphql::ContextSelectionSet<'_>,
                _field: &async_graphql::Positioned<async_graphql::parser::types::Field>,
            ) -> async_graphql::ServerResult<async_graphql::Value> {
                ::std::future::ready(()).await;
                ::std::result::Result::Ok(<Self as async_graphql::InputType>::to_value(self))
            }
        }

        impl ::std::convert::From<$name> for async_graphql::Value {
            fn from(value: $name) -> async_graphql::Value {
                async_graphql::resolver_utils::enum_value(value)
            }
        }
    };
}

macro_rules! node_list_items {
    ($list:ident) => {
        #[async_graphql::ComplexObject]
        impl $list {
            #[graphql(skip)]
            #[expect(
                clippy::unused_async_trait_impl,
                reason = "async-graphql Interface macro awaits these field methods"
            )]
            pub async fn node_items(
                &self,
                _ctx: &async_graphql::Context<'_>,
            ) -> async_graphql::Result<Vec<crate::graphql::node_list::Node>> {
                Ok(self
                    .nodes
                    .iter()
                    .cloned()
                    .map(crate::graphql::node_list::Node::from)
                    .collect())
            }

            #[graphql(skip)]
            #[expect(
                clippy::unused_async_trait_impl,
                reason = "async-graphql Interface macro awaits these field methods"
            )]
            pub async fn edge_items(
                &self,
                _ctx: &async_graphql::Context<'_>,
            ) -> async_graphql::Result<Vec<crate::graphql::node_list::Edge>> {
                Ok(self
                    .edges
                    .iter()
                    .cloned()
                    .map(crate::graphql::node_list::Edge::from)
                    .collect())
            }
        }
    };
}

macro_rules! node_list_connection {
    ($list:ident, $node:ty, $edge:ident) => {
        impl $list {
            #[must_use]
            pub fn from_nodes(nodes: Vec<$node>) -> Self {
                let (edges, page_info, total_count) =
                    crate::graphql::node_list::connection(&nodes, |cursor, node| $edge {
                        cursor,
                        node,
                    });
                Self {
                    nodes,
                    edges,
                    page_info,
                    total_count,
                }
            }
        }
    };
}
