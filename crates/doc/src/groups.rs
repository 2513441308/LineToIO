use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::{ElementId, ElementStore};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Groups(BTreeMap<ElementId, Arc<[ElementId]>>);

impl Groups {
    fn insert(&mut self, ids: Vec<ElementId>) {
        let ids: Arc<[ElementId]> = ids.into();
        for &id in ids.iter() {
            self.0.insert(id, ids.clone());
        }
    }

    pub(super) fn forget(&mut self, id: ElementId) {
        if let Some(group) = self.0.remove(&id) {
            let remaining: Vec<_> = group.iter().copied().filter(|&i| i != id).collect();
            if remaining.len() >= 2 {
                self.insert(remaining);
            } else if let Some(id) = remaining.first() {
                self.0.remove(id);
            }
        }
    }
}

impl ElementStore {
    pub fn group_of(&self, id: ElementId) -> Option<&[ElementId]> {
        self.structure.groups.0.get(&id).map(AsRef::as_ref)
    }

    pub fn groups(&self) -> impl Iterator<Item = &[ElementId]> {
        self.structure
            .groups
            .0
            .iter()
            .filter_map(|(&id, group)| (group[0] == id).then_some(group.as_ref()))
    }

    pub fn expand_groups(&self, roots: &[ElementId]) -> Vec<ElementId> {
        let mut seen = BTreeSet::new();
        let mut result = Vec::new();
        for &id in roots {
            if seen.insert(id) {
                result.push(id);
                if let Some(group) = self.group_of(id) {
                    result.extend(group.iter().copied().filter(|id| seen.insert(*id)));
                }
            }
        }
        result
    }

    pub fn can_group(&self, ids: &[ElementId]) -> bool {
        self.group_targets(ids).is_ok()
    }

    pub fn can_ungroup(&self, ids: &[ElementId]) -> bool {
        self.ungroup_targets(ids).is_ok()
    }

    pub fn group(&mut self, roots: &[ElementId]) -> Result<Vec<ElementId>, &'static str> {
        let ids = self.group_targets(roots)?;
        let groups = &mut Arc::make_mut(&mut self.structure).groups;
        groups.insert(ids.clone());
        Ok(ids)
    }

    pub fn ungroup(&mut self, roots: &[ElementId]) -> Result<Vec<ElementId>, &'static str> {
        let ids = self.ungroup_targets(roots)?;
        let groups = &mut Arc::make_mut(&mut self.structure).groups.0;
        for id in &ids {
            groups.remove(id);
        }
        Ok(ids)
    }

    pub fn restore_group(&mut self, mut ids: Vec<ElementId>) -> Result<(), &'static str> {
        ids.sort_unstable();
        if !self.valid_group_members(&ids)
            || ids.windows(2).any(|pair| pair[0] == pair[1])
            || ids.iter().any(|&id| self.group_of(id).is_some())
        {
            return Err("invalid_group");
        }
        Arc::make_mut(&mut self.structure).groups.insert(ids);
        Ok(())
    }

    fn valid_group_members(&self, ids: &[ElementId]) -> bool {
        ids.len() >= 2
            && ids.iter().all(|&id| {
                self.get(id).is_some() && self.element_layer(id) == self.element_layer(ids[0])
            })
    }

    fn group_targets(&self, roots: &[ElementId]) -> Result<Vec<ElementId>, &'static str> {
        let mut ids = self.expand_groups(roots);
        ids.sort_unstable();
        if !self.valid_group_members(&ids) {
            return Err("invalid_group");
        }
        if self.group_of(ids[0]) == Some(ids.as_slice()) {
            return Err("unchanged");
        }
        if ids.iter().any(|&id| self.is_locked(id)) {
            return Err("locked_member");
        }
        Ok(ids)
    }

    fn ungroup_targets(&self, roots: &[ElementId]) -> Result<Vec<ElementId>, &'static str> {
        let ids = self.expand_groups(roots);
        let groups: Vec<_> = ids
            .into_iter()
            .filter(|&id| self.group_of(id).is_some())
            .collect();
        if groups.is_empty() {
            return Err("unchanged");
        }
        if groups.iter().any(|&id| self.is_locked(id)) {
            return Err("locked_member");
        }
        Ok(groups)
    }
}
