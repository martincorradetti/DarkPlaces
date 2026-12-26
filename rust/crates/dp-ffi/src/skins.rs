//! Files that give the meshes of a model other materials, as `model_shared.c` keeps them in memory.

#[cfg(feature = "model_alias")]
use core::iter;

use crate::pool::PoolBox;

/// `skinfileitem_t`: the material that a mesh gets.
#[repr(C)]
#[derive(Debug)]
pub struct Replacement {
    pub(crate) next: Option<PoolBox<Replacement>>,
    /// The name of the mesh, which ends with a zero.
    pub mesh: [u8; 128],
    /// The name of the material, in the same way.
    pub material: [u8; 128],
}

/// `skinfile_t`: the materials for all meshes of a model, and those for the next look.
#[repr(C)]
#[derive(Debug)]
pub struct Skin {
    pub(crate) next: Option<PoolBox<Skin>>,
    pub(crate) items: Option<PoolBox<Replacement>>,
}

/// Frees a list from the start on, because dropping it would need a call for each part.
impl Drop for Skin {
    fn drop(&mut self) {
        let mut skin = self.next.take();
        while let Some(mut this) = skin {
            skin = this.next.take();
        }
        let mut item = self.items.take();
        while let Some(mut this) = item {
            item = this.next.take();
        }
    }
}

impl Replacement {
    /// Both must be shorter than the space for them.
    #[cfg(feature = "model_shared_materials")]
    pub(crate) fn new(mesh: &[u8], material: &[u8]) -> Self {
        let mut item = Self {
            next: None,
            mesh: [0; 128],
            material: [0; 128],
        };
        item.mesh[..mesh.len()].copy_from_slice(mesh);
        item.material[..material.len()].copy_from_slice(material);
        item
    }
}

impl Skin {
    /// This one and all that follow.
    #[cfg(feature = "model_alias")]
    pub(crate) fn all(&self) -> impl Iterator<Item = &Skin> {
        iter::successors(Some(self), |skin| skin.next.as_deref())
    }

    /// The materials for all meshes, the last line of the file first.
    #[cfg(feature = "model_alias")]
    pub(crate) fn replacements(&self) -> impl Iterator<Item = &Replacement> {
        iter::successors(self.items.as_deref(), |item| item.next.as_deref())
    }
}
