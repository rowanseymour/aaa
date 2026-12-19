//! How many pipelines the render world is still compiling, for the main
//! world to wait on.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};

#[derive(Resource, Clone, Default)]
pub(crate) struct Compiling(Arc<AtomicUsize>);

impl Compiling {
    /// As of the last frame the render world finished.
    pub(crate) fn count(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn set(&self, n: usize) {
        self.0.store(n, Ordering::Relaxed);
    }

    /// Keeps the count, once however many plugins ask for it.
    pub(crate) fn install(app: &mut App) {
        if app.world().contains_resource::<Compiling>() {
            return;
        }
        let compiling = Compiling::default();
        app.insert_resource(compiling.clone());
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            // Once this frame's new pipelines have been taken up.
            let counted = count.in_set(RenderSystems::Cleanup);
            render
                .insert_resource(compiling)
                .add_systems(Render, counted);
        }
    }
}

fn count(cache: Res<PipelineCache>, compiling: Res<Compiling>) {
    compiling
        .0
        .store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}
