// BM::GitClient — Tag wrapper
// Ported from src/git/Tag.h/.cpp and TagRef.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::Result;
use super::signature::Signature;
use git2::Oid;

/// Represents a git tag (lightweight or annotated).
#[derive(Debug, Clone)]
pub struct Tag {
    pub name: String,
    pub target: Oid,
    pub message: Option<String>,
    pub tagger: Option<Signature>,
    pub is_annotated: bool,
}

impl Tag {
    /// List all tags in the repository.
    pub fn list(repo: &git2::Repository) -> Result<Vec<Tag>> {
        let mut tags = Vec::new();
        repo.tag_foreach(|id, name_bytes| {
            let name = String::from_utf8_lossy(name_bytes)
                .trim_start_matches("refs/tags/")
                .to_string();
            if let Ok(obj) = repo.find_object(id, None) {
                let (message, tagger, is_annotated) = if obj.kind() == Some(git2::ObjectType::Tag) {
                    if let Ok(tag_obj) = repo.find_tag(id) {
                        (
                            tag_obj.message().ok().flatten().map(|s| s.to_string()),
                            tag_obj.tagger().map(|s| Signature::from_git2(&s)),
                            true,
                        )
                    } else {
                        (None, None, false)
                    }
                } else {
                    (None, None, false)
                };
                let target = obj.peel(git2::ObjectType::Commit).map(|o| o.id()).unwrap_or(id);
                tags.push(Tag { name, target, message, tagger, is_annotated });
            }
            true
        })?;
        Ok(tags)
    }

    /// Create a lightweight tag.
    pub fn create_lightweight(repo: &git2::Repository, name: &str, target: Oid, force: bool) -> Result<()> {
        let obj = repo.find_object(target, None)?;
        repo.tag_lightweight(name, &obj, force)?;
        Ok(())
    }

    /// Create an annotated tag.
    pub fn create_annotated(repo: &git2::Repository, name: &str, target: Oid,
                            message: &str, tagger: &Signature, force: bool) -> Result<()> {
        let obj = repo.find_object(target, None)?;
        let sig = tagger.to_git2()?;
        repo.tag(name, &obj, &sig, message, force)?;
        Ok(())
    }

    /// Delete a tag.
    pub fn delete(repo: &git2::Repository, name: &str) -> Result<()> {
        repo.tag_delete(name)?;
        Ok(())
    }
}
