use slop_media_organizer::grid::RecordId;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use super::Job;

fn key(path: &Path) -> PathBuf {
    path.with_file_name(
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase(),
    )
}

// Reserve both endpoints before writing anything, independent of job order.
pub(super) fn conflicts(jobs: &[Job]) -> HashSet<RecordId> {
    let mut owners = HashMap::new();
    let mut blocked = HashSet::new();
    for job in jobs {
        if let Some(target) = &job.target {
            for path in [&job.path, target] {
                if let Some(other) = owners.insert(key(path), job.record)
                    && other != job.record
                {
                    blocked.extend([other, job.record]);
                }
            }
        }
    }
    blocked
}
