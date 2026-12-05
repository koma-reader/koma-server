pub mod category_mutation;
pub mod category_query;
pub mod image_mutation;
pub mod meta_mutation;
pub mod meta_query;

#[cfg(test)]
mod tests;

use async_graphql::MergedObject;

pub use category_mutation::{
    CategoryMetaTypeInput, CategoryMutationOps, CreateCategoryInput, CreateCategoryPayload,
    DeleteCategoryInput, DeleteCategoryMetaInput, DeleteCategoryMetaPayload,
    DeleteCategoryMetasInput, DeleteCategoryMetasItem, DeleteCategoryMetasPayload,
    DeleteCategoryPayload, SetCategoryMetaInput, SetCategoryMetaPayload, SetCategoryMetasInput,
    SetCategoryMetasItem, SetCategoryMetasPayload, UpdateCategoriesInput, UpdateCategoriesPayload,
    UpdateCategoryInput, UpdateCategoryOrderInput, UpdateCategoryOrderPayload, UpdateCategoryPatch,
    UpdateCategoryPayload, UpdateMangaCategoriesInput, UpdateMangaCategoriesPatch,
    UpdateMangaCategoriesPayload, UpdateMangasCategoriesInput, UpdateMangasCategoriesPayload,
};
pub use category_query::{
    CategoryCondition, CategoryFilter, CategoryOrder, CategoryOrderBy, CategoryQueryOps,
};
pub use image_mutation::{
    ClearCachedImagesInput, ClearCachedImagesPayload, ImageCacheDirs, ImageMutationOps,
};
pub use meta_mutation::{
    DeleteGlobalMetaInput, DeleteGlobalMetaPayload, DeleteGlobalMetasInput,
    DeleteGlobalMetasPayload, GlobalMetaTypeInput, MetaMutationOps, SetGlobalMetaInput,
    SetGlobalMetaPayload, SetGlobalMetasInput, SetGlobalMetasPayload,
};
pub use meta_query::{MetaCondition, MetaFilter, MetaOrder, MetaOrderBy, MetaQueryOps};

#[derive(MergedObject, Default)]
pub struct CategoryQuery(pub CategoryQueryOps, pub MetaQueryOps);

#[derive(MergedObject, Default)]
pub struct CategoryMutation(
    pub CategoryMutationOps,
    pub MetaMutationOps,
    pub ImageMutationOps,
);
