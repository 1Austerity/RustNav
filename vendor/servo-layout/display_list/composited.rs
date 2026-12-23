/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: animar `transform` u `opacity` sin rehacer el dibujo.
//!
//! Un punto que late en una esquina obligaba a volver a colocar y a dibujar la página entera en
//! cada fotograma. WebRender sabe cambiar una transformación o una opacidad de una lista de dibujo
//! que ya tiene, si en ella figura con una clave en vez de con su valor.
//!
//! Llevan clave solo los elementos que cambian en varios fotogramas seguidos, sea por una animación
//! de CSS o porque los mueve la página ([`CompositedHistory`]). Mientras lo único que cambie sean
//! ellos, [`StackingContextTree::update_composited`] pone los valores nuevos en el árbol que ya hay
//! y devuelve lo que hay que mandar. Si algo no encaja no toca nada, y se rehace todo como siempre.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use app_units::Au;
use paint_api::display_list::{CompositedUpdate, SpatialTreeNodeInfo};
use parking_lot::Mutex;
use rustc_hash::{FxHashMap, FxHashSet};
use servo_base::Epoch;
use servo_base::id::ScrollTreeNodeId;
use style::dom::OpaqueNode;
use webrender_api::units::LayoutTransform;
use webrender_api::{PipelineId, PropertyBinding, PropertyBindingKey};

use super::{StackingContextTree, ToWebRender, root_scroll_area};
use crate::fragment_tree::{BoxFragment, Fragment, FragmentFlags, FragmentTree};
use crate::geom::{PhysicalRect, PhysicalVec};
use crate::layout_box_base::LayoutBoxBase;
use crate::style_ext::ComputedValuesExt;

/// Sin cambios durante este tiempo, un elemento deja de contar como animado.
const QUIET_TIME: Duration = Duration::from_millis(250);

/// Lo que cambia en una pasada de estilos.
#[derive(Default)]
pub(crate) struct CompositedDamage(Mutex<CompositedDamageInner>);

#[derive(Default)]
struct CompositedDamageInner {
    /// Ha cambiado algo más, así que hay que rehacer el dibujo.
    other_damage: bool,
    changed: ChangedFragments,
}

/// Las cajas de los elementos en los que solo han cambiado `transform` u `opacity`.
type ChangedFragments = Vec<(OpaqueNode, Vec<Arc<BoxFragment>>)>;

impl CompositedDamage {
    pub(crate) fn add_other_damage(&self) {
        self.0.lock().other_damage = true;
    }

    pub(crate) fn add_element(&self, node: OpaqueNode, fragments: Vec<Arc<BoxFragment>>) {
        let mut inner = self.0.lock();
        // Sin cajas no se sabe a qué afecta: puede ser una parte de un `<svg>`.
        inner.other_damage |= fragments.is_empty();
        inner.changed.push((node, fragments));
    }

    /// Los cambios, si no ha habido de otra clase.
    pub(crate) fn take_changes(&self) -> Option<ChangedFragments> {
        let inner = std::mem::take(&mut *self.0.lock());
        (!inner.other_damage && !inner.changed.is_empty()).then_some(inner.changed)
    }
}

pub(crate) fn push_box_fragments(base: &LayoutBoxBase, result: &mut Vec<Arc<BoxFragment>>) {
    for fragment in base.fragments().iter() {
        match fragment {
            Fragment::Box(fragment) | Fragment::Float(fragment) => result.push(fragment.clone()),
            Fragment::LayoutRoot(layout_root) => {
                if let Fragment::Box(fragment) | Fragment::Float(fragment) = &*layout_root.inner() {
                    result.push(fragment.clone());
                }
            },
            _ => {},
        }
    }
}

/// Qué elementos han cambiado hace poco y en cuántos fotogramas.
#[derive(Default)]
pub(crate) struct CompositedHistory(FxHashMap<OpaqueNode, Changes>);

struct Changes {
    frames: u32,
    last_epoch: Epoch,
    last_time: Instant,
}

impl CompositedHistory {
    pub(crate) fn add(&mut self, node: OpaqueNode, epoch: Epoch) {
        let now = Instant::now();
        let changes = self.0.entry(node).or_insert(Changes {
            frames: 1,
            last_epoch: epoch,
            last_time: now,
        });
        if now.duration_since(changes.last_time) > QUIET_TIME {
            changes.frames = 1;
        } else if changes.last_epoch != epoch {
            changes.frames = changes.frames.saturating_add(1);
        }
        changes.last_epoch = epoch;
        changes.last_time = now;
    }

    /// Los elementos que se están moviendo. Olvida los que ya no.
    pub(crate) fn animated_nodes(&mut self) -> FxHashSet<OpaqueNode> {
        self.0
            .retain(|_, changes| changes.last_time.elapsed() <= QUIET_TIME);
        self.0
            .iter()
            .filter(|(_, changes)| changes.frames > 1)
            .map(|(node, _)| *node)
            .collect()
    }
}

/// Lo que falta por mandar, y si queda por hacer un dibujo sin claves cuando todo se pare. Con
/// clave, WebRender no ajusta a píxeles enteros lo que hay dentro.
#[derive(Default)]
pub(crate) struct CompositedState {
    pub(crate) history: CompositedHistory,
    pub(crate) pending: CompositedUpdate,
    pub(crate) last_update: Option<Instant>,
}

impl CompositedState {
    pub(crate) fn needs_to_settle(&self) -> bool {
        self.last_update
            .is_some_and(|last_update| last_update.elapsed() > QUIET_TIME)
    }
}

struct CompositedElement {
    fragment: Arc<BoxFragment>,
    containing_block_rect: PhysicalRect<Au>,
    spatial_node: Option<ScrollTreeNodeId>,
    /// Su transformación lo aplasta del todo, así que no está en el dibujo.
    is_collapsed: bool,
    transform_key: PropertyBindingKey<LayoutTransform>,
    /// La opacidad que hay ahora en el dibujo, si no es 1.
    opacity: Option<f32>,
    opacity_key: PropertyBindingKey<f32>,
}

/// Los elementos con clave de un [`StackingContextTree`].
#[derive(Default)]
pub(crate) struct CompositedElements {
    nodes: FxHashSet<OpaqueNode>,
    elements: Vec<CompositedElement>,
    by_fragment: FxHashMap<*const BoxFragment, usize>,
    by_spatial_node: FxHashMap<usize, usize>,
    scroll_frames: FxHashMap<usize, (Arc<BoxFragment>, PhysicalVec<Au>)>,
}

impl CompositedElements {
    pub(crate) fn new(nodes: FxHashSet<OpaqueNode>) -> Self {
        Self {
            nodes,
            ..Default::default()
        }
    }

    fn element_mut(
        &mut self,
        fragment: &Arc<BoxFragment>,
        containing_block_rect: &PhysicalRect<Au>,
    ) -> Option<(usize, &mut CompositedElement)> {
        // El fondo del elemento raíz se dibuja fuera de él.
        if self.nodes.is_empty() ||
            !self.nodes.contains(&fragment.base.tag?.node) ||
            fragment.base.flags.contains(FragmentFlags::IS_ROOT_ELEMENT)
        {
            return None;
        }
        let elements = &mut self.elements;
        let index = *self
            .by_fragment
            .entry(Arc::as_ptr(fragment))
            .or_insert_with(|| {
                elements.push(CompositedElement {
                    fragment: fragment.clone(),
                    containing_block_rect: *containing_block_rect,
                    spatial_node: None,
                    is_collapsed: false,
                    transform_key: Default::default(),
                    opacity: None,
                    opacity_key: Default::default(),
                });
                elements.len() - 1
            });
        Some((index, &mut self.elements[index]))
    }

    pub(crate) fn note_transform(
        &mut self,
        fragment: &Arc<BoxFragment>,
        containing_block_rect: &PhysicalRect<Au>,
        spatial_node: ScrollTreeNodeId,
    ) {
        if let Some((index, element)) = self.element_mut(fragment, containing_block_rect) {
            element.spatial_node = Some(spatial_node);
            self.by_spatial_node.insert(spatial_node.index, index);
        }
    }

    pub(crate) fn note_collapsed(
        &mut self,
        fragment: &Arc<BoxFragment>,
        containing_block_rect: &PhysicalRect<Au>,
    ) {
        if let Some((_, element)) = self.element_mut(fragment, containing_block_rect) {
            element.is_collapsed = true;
        }
    }

    pub(crate) fn note_opacity(
        &mut self,
        fragment: &Arc<BoxFragment>,
        containing_block_rect: &PhysicalRect<Au>,
    ) {
        let opacity = fragment.style().get_effects().opacity;
        if opacity != 1. &&
            let Some((_, element)) = self.element_mut(fragment, containing_block_rect)
        {
            element.opacity = Some(opacity);
        }
    }

    pub(crate) fn note_scroll_frame(
        &mut self,
        fragment: &Arc<BoxFragment>,
        offset: PhysicalVec<Au>,
        spatial_node: ScrollTreeNodeId,
    ) {
        if !self.nodes.is_empty() {
            self.scroll_frames
                .insert(spatial_node.index, (fragment.clone(), offset));
        }
    }

    /// Cada lista de dibujo usa claves nuevas, para que no valga lo que se mandó para la anterior.
    pub(crate) fn renew_keys(&mut self, pipeline_id: PipelineId) {
        static NEXT_KEY: AtomicU32 = AtomicU32::new(0);
        // El bit más alto las separa de las que reparte `Painter`, y el resto de las de otro
        // proceso.
        let namespace = u64::from(pipeline_id.0 | 0x8000_0000) << 32;
        let next_key = || namespace | u64::from(NEXT_KEY.fetch_add(1, Ordering::Relaxed));
        for element in &mut self.elements {
            element.transform_key = PropertyBindingKey::new(next_key());
            element.opacity_key = PropertyBindingKey::new(next_key());
        }
    }

    pub(crate) fn transform_binding(
        &self,
        spatial_node_index: usize,
        transform: LayoutTransform,
    ) -> PropertyBinding<LayoutTransform> {
        match self.by_spatial_node.get(&spatial_node_index) {
            Some(index) => {
                PropertyBinding::Binding(self.elements[*index].transform_key, transform)
            },
            None => PropertyBinding::Value(transform),
        }
    }

    pub(crate) fn opacity_binding(
        &self,
        fragment: &Arc<BoxFragment>,
        opacity: f32,
    ) -> PropertyBinding<f32> {
        match self.by_fragment.get(&Arc::as_ptr(fragment)) {
            Some(index) if self.elements[*index].opacity.is_some() => {
                PropertyBinding::Binding(self.elements[*index].opacity_key, opacity)
            },
            _ => PropertyBinding::Value(opacity),
        }
    }
}

impl StackingContextTree {
    /// Pone en este árbol las transformaciones y opacidades nuevas de `changed`. Devuelve `None`,
    /// sin haber cambiado nada, si hay que rehacerlo.
    pub(crate) fn update_composited(
        &mut self,
        changed: &[(OpaqueNode, Vec<Arc<BoxFragment>>)],
        fragment_tree: &FragmentTree,
    ) -> Option<CompositedUpdate> {
        let mut update = CompositedUpdate::default();
        let mut new_opacities = Vec::new();

        for fragment in changed.iter().flat_map(|(_, fragments)| fragments) {
            let index = self
                .composited
                .by_fragment
                .get(&Arc::as_ptr(fragment))
                .copied();
            let element = index.map(|index| &self.composited.elements[index]);
            let with_style = fragment.with_style();
            let style = with_style.style();

            if let Some(element) = element.filter(|element| element.is_collapsed) {
                let transform = with_style
                    .transform_reference_frame_data_if_necessary(&element.containing_block_rect)?
                    .transform;
                if transform.is_invertible() {
                    return None;
                }
                continue;
            }

            let spatial_node = element.and_then(|element| element.spatial_node);
            if style.has_effective_transform(fragment.base.flags) != spatial_node.is_some() {
                return None;
            }
            // Pasar por 1 cambia lo que hace falta dibujar, y dejar de ser transparente del todo
            // cuenta para saber cuándo se ha visto el contenido por primera vez.
            let opacity = style.get_effects().opacity;
            let old_opacity = element.and_then(|element| element.opacity);
            if (opacity != 1.) != old_opacity.is_some() ||
                (old_opacity == Some(0.) && opacity != 0.)
            {
                return None;
            }

            let (Some(index), Some(element)) = (index, element) else {
                continue;
            };
            if let Some(spatial_node) = spatial_node {
                let transform = with_style
                    .transform_reference_frame_data_if_necessary(&element.containing_block_rect)?
                    .transform;
                if !transform.is_invertible() {
                    return None;
                }
                // Con un ritmo a saltos, muchos fotogramas son iguales que el anterior.
                let is_same = matches!(
                    &self.paint_info.scroll_tree.get_node(spatial_node).info,
                    SpatialTreeNodeInfo::ReferenceFrame(info)
                        if *info.transform.to_transform() == transform
                );
                if !is_same {
                    update
                        .transforms
                        .push((spatial_node, element.transform_key.with(transform)));
                }
            }
            if old_opacity.is_some_and(|old_opacity| old_opacity != opacity) {
                update.opacities.push(element.opacity_key.with(opacity));
                new_opacities.push((index, opacity));
            }
        }

        // Al moverse, algo puede salirse más o menos de lo que lo contiene.
        let scroll_tree = &self.paint_info.scroll_tree;
        let mut visited = FxHashSet::default();
        for (spatial_node, _) in &update.transforms {
            let mut ancestor = scroll_tree.get_node(*spatial_node).parent;
            while let Some(node_id) = ancestor {
                if !visited.insert(node_id.index) {
                    break;
                }
                let node = scroll_tree.get_node(node_id);
                if let SpatialTreeNodeInfo::Scroll(info) = &node.info {
                    if node_id == self.paint_info.root_scroll_node_id {
                        // El fondo de la página depende de su tamaño.
                        if root_scroll_area(fragment_tree, false) != info.content_rect {
                            return None;
                        }
                    } else {
                        let (fragment, offset) =
                            self.composited.scroll_frames.get(&node_id.index)?;
                        let area = fragment
                            .with_style()
                            .scrollable_overflow()
                            .translate(*offset)
                            .to_webrender();
                        if area != info.content_rect {
                            // Puede que ya no se pueda estar tan desplazado.
                            if info.offset != Default::default() {
                                return None;
                            }
                            update.scrollable_areas.push((node_id, area));
                        }
                    }
                }
                ancestor = node.parent;
            }
        }

        self.paint_info
            .scroll_tree
            .apply_composited_update(&update);
        for (index, opacity) in new_opacities {
            self.composited.elements[index].opacity = Some(opacity);
        }
        Some(update)
    }
}
