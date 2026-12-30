use std::future;
use std::panic;

use tokio::task::JoinSet;

use crate::domain::catalogue::RoadmapEntry;
use crate::domain::roadmap::TreeId;
use crate::roadmaps::{Roadmaps, RoadmapsError};

// Looks inside the person's roadmaps, a few at a time. What is still under way ends with it.
pub struct CatalogueReader<R> {
    roadmaps: R,
    calls: JoinSet<(TreeId, Result<Vec<RoadmapEntry>, RoadmapsError>)>,
}

impl<R: Roadmaps + Clone + Send + 'static> CatalogueReader<R> {
    const AT_ONCE: usize = 4;

    pub fn new(roadmaps: R) -> CatalogueReader<R> {
        CatalogueReader {
            roadmaps,
            calls: JoinSet::new(),
        }
    }

    pub fn has_room(&self) -> bool {
        self.calls.len() < Self::AT_ONCE
    }

    pub fn start(&mut self, tree: TreeId) {
        let roadmaps = self.roadmaps.clone();

        self.calls.spawn(async move {
            let inside = roadmaps.list_inside(&tree).await;
            (tree, inside)
        });
    }

    // Waits for ever while nothing is under way.
    pub async fn next(&mut self) -> (TreeId, Result<Vec<RoadmapEntry>, RoadmapsError>) {
        match self.calls.join_next().await {
            Some(Ok(read)) => read,
            Some(Err(broken)) => panic::resume_unwind(broken.into_panic()),
            None => future::pending().await,
        }
    }
}
