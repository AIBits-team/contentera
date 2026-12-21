//! Schema pinning: which ready nodes may serve a request.
//!
//! During a schema change the nodes of a pool move to the new version within
//! milliseconds (`LISTEN/NOTIFY`) or a lease (ADR-016), and the gateway learns
//! it from `/ready` and from the `X-Contentera-Schema-Version` header of every
//! response. In that window:
//!
//! - a request carrying `X-Contentera-Schema-Version: N` goes only to nodes
//!   known at `N` or newer. If none is known there yet, it goes to the newest
//!   ones anyway: the node compares with the database and reloads before it
//!   serves a request that asks for a newer version than it has, so the
//!   request is never served with an older schema than it asked for;
//! - otherwise the nodes at the newest version seen in the pool are preferred
//!   (`pin_newest`), so a client does not see the schema go back and forth
//!   between two requests.

/// The ready nodes' versions in, the indexes of those allowed to serve out
/// (never empty when the input is not).
pub fn eligible(versions: &[i64], min: Option<i64>, pin_newest: bool) -> Vec<usize> {
    if versions.is_empty() {
        return Vec::new();
    }
    let floor = min.unwrap_or(i64::MIN);
    let mut out: Vec<usize> = (0..versions.len())
        .filter(|&i| versions[i] >= floor)
        .collect();
    if out.is_empty() {
        // nobody is known at the version asked for: the newest nodes catch
        // up on the request itself
        out = (0..versions.len()).collect();
        let newest = versions.iter().copied().max().unwrap_or_default();
        out.retain(|&i| versions[i] == newest);
        return out;
    }
    if pin_newest {
        let newest = out.iter().map(|&i| versions[i]).max().unwrap_or_default();
        out.retain(|&i| versions[i] == newest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_at_one_version_all_serve() {
        assert_eq!(eligible(&[4, 4, 4], None, true), vec![0, 1, 2]);
        assert_eq!(eligible(&[], Some(1), true), Vec::<usize>::new());
    }

    #[test]
    fn the_newest_nodes_are_preferred_while_a_change_spreads() {
        assert_eq!(eligible(&[4, 5, 4], None, true), vec![1]);
        assert_eq!(eligible(&[4, 5, 4], None, false), vec![0, 1, 2]);
    }

    #[test]
    fn a_requested_version_excludes_older_nodes() {
        assert_eq!(eligible(&[4, 5, 6], Some(5), false), vec![1, 2]);
        assert_eq!(eligible(&[4, 5, 6], Some(5), true), vec![2]);
        assert_eq!(eligible(&[5, 5, 4], Some(5), true), vec![0, 1]);
    }

    #[test]
    fn a_version_nobody_has_yet_goes_to_the_newest_nodes() {
        assert_eq!(eligible(&[4, 5, 5], Some(9), false), vec![1, 2]);
        assert_eq!(eligible(&[3], Some(9), true), vec![0]);
    }
}
