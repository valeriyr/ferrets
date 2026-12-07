//! Progress of an in-flight form change.

use bevy_ecs::prelude::*;
use ferrets_content::{entity_type_def::EntityTypeId, pool_def::PoolId};
use ferrets_math::FixedU64;

use crate::{components::patience::Patience, reservation::Reservation};

/// A change of form under way.
#[derive(Debug, Clone)]
pub struct MorphUnderWay {
    /// Ticks spent so far.
    pub progress: u32,
    /// The ground held ahead for the destination footprint, on the plane the
    /// destination stands on. `None` when nothing is held ahead: the
    /// transition does not reserve, or the entity was off the grid when the
    /// change began.
    pub reservation: Option<Reservation>,
    /// What each pool held when the change started.
    pub before: Vec<(PoolId, FixedU64)>,
    /// Whether what it was paid for may still come back.
    pub refundability: Refundability,
}

/// Whether a change of form under way may still give back what it was paid
/// for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refundability {
    /// As its transition's cancel terms say.
    AsDeclared,
    /// Never: the entity changed hands after the change was paid for, and
    /// what it took stays spent.
    NonRefundable,
}

/// How far a change of form has come.
#[derive(Debug, Clone)]
pub enum MorphStage {
    /// Not begun: nothing paid or reserved, the entity in its own form,
    /// waiting on bodies making way off the ground the change needs.
    Clearing(Patience),
    /// Begun: paid, the destination's supply held, the interim form worn.
    UnderWay(MorphUnderWay),
}

/// A Morph order's change of form on this entity.
#[derive(Component, Debug, Clone)]
pub struct MorphComponent {
    /// The type the entity was when the order started, which declares the
    /// transition: the terms are read from it, and a change that ends early
    /// returns to it.
    pub from: EntityTypeId,
    /// The name of the type being changed into.
    pub into: String,
    /// How far the change has come.
    pub stage: MorphStage,
}

impl MorphComponent {
    /// A change of `from` into `into` not begun, that has not waited yet.
    pub fn clearing(from: EntityTypeId, into: String) -> Self {
        Self {
            from,
            into,
            stage: MorphStage::Clearing(Patience::starting()),
        }
    }

    /// A change of `from` into `into` begun this tick, its pools holding
    /// `before`, no ground reserved yet.
    pub fn under_way(from: EntityTypeId, into: String, before: Vec<(PoolId, FixedU64)>) -> Self {
        Self {
            from,
            into,
            stage: MorphStage::UnderWay(MorphUnderWay {
                progress: 0,
                reservation: None,
                before,
                refundability: Refundability::AsDeclared,
            }),
        }
    }

    /// Whether the change has begun.
    pub fn is_under_way(&self) -> bool {
        self.as_under_way().is_some()
    }

    /// The change under way, or `None` while it has not begun.
    pub fn as_under_way(&self) -> Option<&MorphUnderWay> {
        match &self.stage {
            MorphStage::Clearing(_) => None,
            MorphStage::UnderWay(under_way) => Some(under_way),
        }
    }

    /// Makes the change under way non-refundable: what was paid for it stays
    /// spent, whatever its cancel terms say.
    ///
    /// Panics if the change has not begun.
    pub(crate) fn make_non_refundable(&mut self) {
        match &mut self.stage {
            MorphStage::UnderWay(under_way) => {
                under_way.refundability = Refundability::NonRefundable;
            }
            MorphStage::Clearing(_) => {
                panic!("only a change under way is made non-refundable")
            }
        }
    }
}
