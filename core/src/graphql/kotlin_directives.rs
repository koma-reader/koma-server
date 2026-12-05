use std::borrow::Cow;

use async_graphql::parser::types::Directive;
use async_graphql::registry::{
    __DirectiveLocation as Loc, Deprecation, MetaDirective, MetaInputValue, Registry,
};
use async_graphql::{ContextDirective, CustomDirective, CustomDirectiveFactory, ServerResult};
use indexmap::IndexMap;

pub struct KotlinDirective {
    name: &'static str,
    description: &'static str,
    locations: &'static [Loc],
    args: &'static [(
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
    )],
}

struct Noop;

impl CustomDirective for Noop {}

impl CustomDirectiveFactory for KotlinDirective {
    fn name(&self) -> Cow<'static, str> {
        Cow::Borrowed(self.name)
    }

    fn register(&self, registry: &mut Registry) {
        let args: IndexMap<String, MetaInputValue> = self
            .args
            .iter()
            .map(|&(name, description, ty, default_value)| {
                (
                    name.to_string(),
                    MetaInputValue {
                        name: name.to_string(),
                        description: Some(description.to_string()),
                        ty: ty.to_string(),
                        deprecation: Deprecation::NoDeprecated,
                        default_value: default_value.map(str::to_string),
                        visible: None,
                        inaccessible: false,
                        tags: Vec::new(),
                        is_secret: false,
                        directive_invocations: Vec::new(),
                    },
                )
            })
            .collect();
        registry.add_directive(MetaDirective {
            name: self.name.to_string(),
            description: Some(self.description.to_string()),
            locations: self.locations.to_vec(),
            args,
            is_repeatable: false,
            visible: None,
            composable: None,
        });
        registry.types.remove("ID");
    }

    fn create(
        &self,
        _ctx: &ContextDirective<'_>,
        _directive: &Directive,
    ) -> ServerResult<Box<dyn CustomDirective>> {
        Ok(Box::new(Noop))
    }
}

pub const DEFER: KotlinDirective = KotlinDirective {
    name: "defer",
    description: "This directive allows results to be deferred during execution",
    locations: &[Loc::FRAGMENT_SPREAD, Loc::INLINE_FRAGMENT],
    args: &[
        (
            "if",
            "Deferred behaviour is controlled by this argument",
            "Boolean!",
            Some("true"),
        ),
        (
            "label",
            "A unique label that represents the fragment being deferred",
            "String",
            None,
        ),
    ],
};

pub const DISABLE_ERROR_PROPAGATION: KotlinDirective = KotlinDirective {
    name: "experimental_disableErrorPropagation",
    description: "This directive disables error propagation when a non nullable field returns null for the given operation.",
    locations: &[Loc::QUERY, Loc::MUTATION, Loc::SUBSCRIPTION],
    args: &[],
};

pub const DEPRECATED: KotlinDirective = KotlinDirective {
    name: "deprecated",
    description: "Marks the field, argument, input field or enum value as deprecated",
    locations: &[
        Loc::FIELD_DEFINITION,
        Loc::ARGUMENT_DEFINITION,
        Loc::ENUM_VALUE,
        Loc::INPUT_FIELD_DEFINITION,
    ],
    args: &[(
        "reason",
        "The reason for the deprecation",
        "String!",
        Some("\"No longer supported\""),
    )],
};
