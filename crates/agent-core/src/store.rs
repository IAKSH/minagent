use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::error::{Error, Result};
use crate::model::ModelSelection;
use crate::session::{Role, Session, SessionEnvironment, SessionSummary};

#[derive(Clone, Debug)]
pub struct SessionStore {
    dir: PathBuf,
}

impl SessionStore {
    pub fn new(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, id: Uuid) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    pub fn list(&self) -> Result<Vec<SessionSummary>> {
        let mut sessions = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            match std::fs::read_to_string(&path)
                .map_err(Error::from)
                .and_then(|text| serde_json::from_str::<Session>(&text).map_err(Error::from))
            {
                Ok(session) => sessions.push(session.summary()),
                Err(error) => eprintln!("skip corrupt session {:?}: {error}", path),
            }
        }
        sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(sessions)
    }

    pub fn load(&self, id: Uuid) -> Result<Session> {
        let path = self.path_for(id);
        if !path.exists() {
            return Err(Error::NotFound(format!("会话 {id}")));
        }
        let text = std::fs::read_to_string(&path)?;
        let mut session: Session = serde_json::from_str(&text)?;
        session.touch();
        Ok(session)
    }

    pub fn save(&self, session: &Session) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path_for(session.id);
        let text = serde_json::to_string_pretty(session)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn delete(&self, id: Uuid) -> Result<()> {
        let path = self.path_for(id);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    pub fn create(&self, workspace: impl Into<String>) -> Result<Session> {
        let session = Session::new(workspace);
        self.save(&session)?;
        Ok(session)
    }

    pub fn create_with_environment(
        &self,
        workspace: impl Into<String>,
        environment: SessionEnvironment,
    ) -> Result<Session> {
        let session = Session::new(workspace).with_environment(environment);
        self.save(&session)?;
        Ok(session)
    }

    /// Upgrade old session files: pin the model and make model notices written
    /// by the first implementation visible. This does not add new notices.
    pub fn migrate_legacy_sessions(&self, selection: Option<ModelSelection>) -> Result<usize> {
        let mut migrated = 0;
        for entry in std::fs::read_dir(&self.dir)? {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let mut session: Session = match std::fs::read_to_string(&path)
                .map_err(Error::from)
                .and_then(|text| serde_json::from_str::<Session>(&text).map_err(Error::from))
            {
                Ok(session) => session,
                Err(error) => {
                    eprintln!("skip corrupt session {:?}: {error}", path);
                    continue;
                }
            };
            let mut changed = false;
            for message in &mut session.messages {
                if message.role == Role::System && message.hidden {
                    message.hidden = false;
                    changed = true;
                }
            }
            if !session.model_state_initialized {
                session.model_selection = selection.clone();
                session.model_state_initialized = true;
                changed = true;
                migrated += 1;
            }
            if changed {
                self.save(&session)?;
            }
        }
        Ok(migrated)
    }

    /// Count persisted sessions that explicitly reference a PRoot environment.
    /// Used to prevent deleting a rootfs still needed by a conversation.
    pub fn environment_references(&self, id: &str) -> Result<usize> {
        let mut count = 0;
        for entry in std::fs::read_dir(&self.dir)? {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let session: Session = match std::fs::read_to_string(&path)
                .map_err(Error::from)
                .and_then(|text| serde_json::from_str(&text).map_err(Error::from))
            {
                Ok(session) => session,
                Err(error) => {
                    eprintln!("skip corrupt session {:?}: {error}", path);
                    continue;
                }
            };
            if session.environment.proot_id() == Some(id) {
                count += 1;
            }
        }
        Ok(count)
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> SessionStore {
        let dir = std::env::temp_dir().join(format!(
            "minagent-store-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        SessionStore::new(dir).unwrap()
    }

    #[test]
    fn counts_only_sessions_referencing_the_requested_proot_environment() {
        let store = temp_store();
        store.create("/tmp/native").unwrap();
        store
            .create_with_environment(
                "/tmp/debian",
                SessionEnvironment::Proot {
                    id: "debian".to_string(),
                },
            )
            .unwrap();
        store
            .create_with_environment(
                "/tmp/debian-2",
                SessionEnvironment::Proot {
                    id: "debian".to_string(),
                },
            )
            .unwrap();
        store
            .create_with_environment(
                "/tmp/alpine",
                SessionEnvironment::Proot {
                    id: "alpine".to_string(),
                },
            )
            .unwrap();

        // Simulate a session written before `environment` existed, plus a corrupt file.
        let mut legacy = serde_json::to_value(Session::new("/tmp/legacy")).unwrap();
        legacy.as_object_mut().unwrap().remove("environment");
        std::fs::write(store.dir().join("legacy.json"), legacy.to_string()).unwrap();
        std::fs::write(store.dir().join("corrupt.json"), "{not json").unwrap();

        assert_eq!(store.environment_references("debian").unwrap(), 2);
        assert_eq!(store.environment_references("alpine").unwrap(), 1);
        assert_eq!(store.environment_references("unknown").unwrap(), 0);
        std::fs::remove_dir_all(store.dir()).ok();
    }

    #[test]
    fn migrates_model_selection_once_without_changing_initialized_sessions() {
        let store = temp_store();
        let mut legacy = serde_json::to_value(Session::new("/tmp/legacy")).unwrap();
        let object = legacy.as_object_mut().unwrap();
        object.remove("model_state_initialized");
        object.remove("model_selection");
        let legacy_id = legacy["id"].as_str().unwrap().to_string();
        std::fs::write(store.dir().join(format!("{legacy_id}.json")), legacy.to_string()).unwrap();

        let selection = ModelSelection {
            provider_id: "provider".to_string(),
            model_id: "model".to_string(),
            reasoning_effort: None,
        };
        assert_eq!(
            store.migrate_legacy_sessions(Some(selection.clone())).unwrap(),
            1
        );
        let migrated: Session = serde_json::from_str(
            &std::fs::read_to_string(store.dir().join(format!("{legacy_id}.json"))).unwrap(),
        )
        .unwrap();
        assert!(migrated.model_state_initialized);
        assert_eq!(migrated.model_selection, Some(selection.clone()));

        let other = ModelSelection {
            provider_id: "other".to_string(),
            model_id: "other".to_string(),
            reasoning_effort: None,
        };
        assert_eq!(store.migrate_legacy_sessions(Some(other)).unwrap(), 0);
        let unchanged: Session = serde_json::from_str(
            &std::fs::read_to_string(store.dir().join(format!("{legacy_id}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(unchanged.model_selection, Some(selection));
        std::fs::remove_dir_all(store.dir()).ok();
    }

    #[test]
    fn makes_legacy_model_notices_visible() {
        let store = temp_store();
        let mut session = Session::new("/tmp/legacy");
        session.append_system("model changed");
        session.messages[0].hidden = true;
        store.save(&session).unwrap();
        assert_eq!(store.migrate_legacy_sessions(None).unwrap(), 0);
        let stored = store.load(session.id).unwrap();
        assert!(!stored.messages[0].hidden);
        std::fs::remove_dir_all(store.dir()).ok();
    }
}
