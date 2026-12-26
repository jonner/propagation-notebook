use std::collections::HashSet;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use serde::Serialize;
use strum::IntoEnumIterator;
use toasty::{Db, Deferred};
use uuid::Uuid;
use zxcvbn::Score;

use crate::error::{AuthError, Error};

pub mod dto;

#[derive(Debug, Clone, toasty::Model)]
pub struct User {
    #[key]
    #[auto]
    pub id: Uuid,
    #[index]
    #[unique]
    pub username: String,
    #[index]
    pub pwhash: String,
    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,
    pub last_login_at: Option<jiff::Timestamp>,

    #[has_many]
    pub user_roles: Deferred<Vec<UserRole>>,
    #[has_many(via=user_roles.role)]
    pub roles: Deferred<Vec<Role>>,
    #[has_many(via=user_roles.role.role_permissions.permission)]
    pub permissions: Deferred<Vec<Permission>>,
    #[has_many]
    pub sessions: toasty::Deferred<Vec<Session>>,
    #[has_one]
    pub profile: toasty::Deferred<Option<UserProfile>>,
    #[has_many]
    pub emails: toasty::Deferred<Vec<UserEmail>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ChangePasswordError {
    #[error(transparent)]
    Db(#[from] toasty::Error),
    #[error(transparent)]
    Auth(#[from] AuthError),
    #[error("Password doesn't meet requirements: {0}")]
    InvalidPassword(String, Vec<String>),
}

impl User {
    pub fn verify_password(&self, password: &str) -> Result<(), AuthError> {
        verify_password(password, &self.pwhash)
    }

    /// Change the stored password for the given user to `new_password`. This
    /// does not do any verification of the existing password, it is merely
    /// a data update. The caller is tasked with verifying that the user is
    /// allowed to change the password, etc.
    pub async fn change_password<E: toasty::Executor>(
        &mut self,
        db: &mut E,
        new_password: &str,
    ) -> Result<(), ChangePasswordError> {
        let entropy = zxcvbn::zxcvbn(new_password, &[&self.username]);
        if entropy.score() < Score::Two {
            let msg = entropy
                .feedback()
                .and_then(|f| f.warning().map(|w| w.to_string()))
                .unwrap_or_else(|| "Password is too weak".to_string());
            let suggestions = entropy
                .feedback()
                .map(|f| f.suggestions().iter().map(|s| s.to_string()).collect())
                .unwrap_or_default();
            return Err(ChangePasswordError::InvalidPassword(msg, suggestions));
        }
        let new_hash = hash_password(new_password)?;
        self.update().pwhash(new_hash).exec(db).await?;
        Ok(())
    }

    /// This doesn't validate the password or provide any security. It just
    /// marks the user as logged in. It is expected that the caller verifies the
    /// password before calling this function
    pub async fn login(
        &mut self,
        db: &mut Db,
        session_hash: &[u8],
        expiration: jiff::Timestamp,
    ) -> Result<(), Error> {
        Session::create()
            .token_hash(Vec::from(session_hash))
            .expires_at(expiration)
            .user_id(self.id)
            .exec(db)
            .await?;
        self.update()
            .last_login_at(jiff::Timestamp::now())
            .exec(db)
            .await?;
        Ok(())
    }

    pub fn has_permission(&self, permission: PermissionCode) -> bool {
        self.permissions
            .get()
            .iter()
            .find(|p| p.code == permission)
            .is_some()
    }
}

#[derive(Debug, Clone, toasty::Model)]
pub struct UserProfile {
    #[key]
    pub user_id: Uuid,
    pub name: Option<String>,
    pub description: Option<String>,
    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    #[belongs_to]
    pub user: Deferred<User>,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct UserEmail {
    #[key]
    pub id: Uuid,
    #[index]
    pub user_id: Uuid,
    #[index]
    pub address: String,
    #[default(false)]
    pub confirmed: bool,
    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    #[belongs_to]
    pub user: Deferred<User>,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct Session {
    #[key]
    #[auto]
    pub id: Uuid,
    #[index]
    #[unique]
    pub token_hash: Vec<u8>,
    #[index]
    pub user_id: Uuid,
    pub expires_at: jiff::Timestamp,
    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    #[belongs_to]
    pub user: toasty::Deferred<User>,
}

// join table for users and roles
#[derive(Debug, Clone, toasty::Model)]
pub struct UserRole {
    #[key]
    #[index]
    pub user_id: Uuid,
    #[key]
    #[index]
    pub role_id: Uuid,
    #[auto]
    pub created_at: jiff::Timestamp,

    #[belongs_to(key=user_id, references=id)]
    pub user: Deferred<User>,
    #[belongs_to(key=role_id, references=id)]
    pub role: Deferred<Role>,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct Role {
    #[key]
    #[auto]
    pub id: Uuid,
    #[index]
    pub name: String,
    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    #[has_many]
    pub role_permissions: Deferred<Vec<RolePermission>>,
    #[has_many(via=role_permissions.permission)]
    pub permissions: Deferred<Vec<Permission>>,
    #[has_many]
    pub user_roles: Deferred<Vec<UserRole>>,
    #[has_many(via=user_roles.user)]
    pub users: Deferred<Vec<User>>,
}

// join table for roles and permissions
#[derive(Debug, Clone, toasty::Model)]
pub struct RolePermission {
    #[key]
    #[index]
    pub role_id: Uuid,
    #[key]
    #[index]
    pub permission_id: Uuid,
    #[auto]
    pub created_at: jiff::Timestamp,

    #[belongs_to(key=permission_id, references=id)]
    pub permission: Deferred<Permission>,
    #[belongs_to(key=role_id, references=id)]
    pub role: Deferred<Role>,
}

#[derive(Debug, Clone, toasty::Model)]
pub struct Permission {
    #[key]
    #[auto]
    pub id: Uuid,
    #[index]
    #[unique]
    pub code: PermissionCode,
    pub description: String,
    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,

    #[has_many]
    pub role_permissions: Deferred<Vec<RolePermission>>,
    #[has_many(via=role_permissions.role)]
    pub roles: Deferred<Vec<Role>>,
}

impl Permission {
    pub async fn populate_database(db: &mut Db) -> Result<usize, Error> {
        let db_permissions = Permission::all()
            .exec(db)
            .await?
            .into_iter()
            .map(|perm| perm.code)
            .collect::<HashSet<_>>();
        let all_codes = PermissionCode::iter().collect::<HashSet<_>>();
        let missing = all_codes.difference(&db_permissions);
        let mut query = Permission::create_many();
        for code in missing {
            query = query.item(
                Permission::create()
                    .code(code)
                    .description(code.to_string()),
            );
        }
        let mut tx = db.transaction().await?;
        let perms = query.exec(&mut tx).await?;
        tx.commit().await?;
        Ok(perms.len())
    }
}

#[derive(
    Debug,
    Clone,
    Copy,
    toasty::Embed,
    PartialEq,
    Eq,
    clap::ValueEnum,
    Serialize,
    strum::EnumIter,
    Hash,
)]
pub enum PermissionCode {
    // ideas: note:create, note:edit, note:vote, propagation:create,
    // propagation:edit, propagation:vote, cleaning:create, cleaning:edit,
    // cleaning:vote,
    #[column(variant = "taxon:sync")]
    TaxonSync,
    #[column(variant = "citation:create")]
    CitationCreate,
    #[column(variant = "citation:edit")]
    CitationEdit,
    #[column(variant = "citation:delete")]
    CitationDelete,
    #[column(variant = "region:sync")]
    RegionSync,
    #[column(variant = "region:create")]
    RegionCreate,
    #[column(variant = "region:delete")]
    RegionDelete,
    #[column(variant = "region:edit")]
    RegionEdit,
    #[column(variant = "taxonpropagation:create")]
    TaxonPropagationCreate,
    #[column(variant = "taxonpropagation:delete")]
    TaxonPropagationDelete,
    #[column(variant = "taxonpropagation:edit")]
    TaxonPropagationEdit,
    #[column(variant = "taxonnote:create")]
    TaxonNoteCreate,
    #[column(variant = "taxonnote:delete")]
    TaxonNoteDelete,
    #[column(variant = "taxonnote:edit")]
    TaxonNoteEdit,
    #[column(variant = "taxoncleaning:create")]
    TaxonCleaningCreate,
    #[column(variant = "taxoncleaning:delete")]
    TaxonCleaningDelete,
    #[column(variant = "taxoncleaning:edit")]
    TaxonCleaningEdit,
    #[column(variant = "admin:console")]
    AdminConsole,
    #[column(variant = "user:list")]
    UserList,
    #[column(variant = "user:create")]
    UserCreate,
    #[column(variant = "user:edit")]
    UserEdit,
    #[column(variant = "user:delete")]
    UserDelete,
    #[column(variant = "user:roles")]
    UserRoles,
    #[column(variant = "role:create")]
    RoleCreate,
    #[column(variant = "role:edit")]
    RoleEdit,
    #[column(variant = "role:delete")]
    RoleDelete,
    #[column(variant = "permission:create")]
    PermissionCreate,
    #[column(variant = "permission:edit")]
    PermissionEdit,
    #[column(variant = "permission:delete")]
    PermissionDelete,
    #[column(variant = "propagation:create")]
    PropagationCreate,
    #[column(variant = "propagation:delete")]
    PropagationDelete,
    #[column(variant = "propagation:edit")]
    PropagationEdit,
    #[column(variant = "observation:create")]
    ObservationCreate,
    #[column(variant = "observation:edit")]
    ObservationEdit,
    #[column(variant = "observation:delete")]
    ObservationDelete,
}

impl std::fmt::Display for PermissionCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                PermissionCode::TaxonSync => "taxon:sync",
                PermissionCode::CitationCreate => "citation:create",
                PermissionCode::CitationEdit => "citation:edit",
                PermissionCode::CitationDelete => "citation:delete",
                PermissionCode::RegionSync => "region:sync",
                PermissionCode::RegionCreate => "region:create",
                PermissionCode::RegionDelete => "region:delete",
                PermissionCode::RegionEdit => "region:edit",
                PermissionCode::TaxonPropagationCreate => "taxonpropagation:create",
                PermissionCode::TaxonPropagationDelete => "taxonpropagation:delete",
                PermissionCode::TaxonPropagationEdit => "taxonpropagation:edit",
                PermissionCode::TaxonNoteCreate => "taxonnote:create",
                PermissionCode::TaxonNoteDelete => "taxonnote:delete",
                PermissionCode::TaxonNoteEdit => "taxonnote:edit",
                PermissionCode::TaxonCleaningCreate => "taxoncleaning:create",
                PermissionCode::TaxonCleaningDelete => "taxoncleaning:delete",
                PermissionCode::TaxonCleaningEdit => "taxoncleaning:edit",
                PermissionCode::AdminConsole => "admin:console",
                PermissionCode::UserList => "user:list",
                PermissionCode::UserCreate => "user:create",
                PermissionCode::UserEdit => "user:edit",
                PermissionCode::UserDelete => "user:delete",
                PermissionCode::UserRoles => "user:roles",
                PermissionCode::RoleCreate => "role:create",
                PermissionCode::RoleEdit => "role:edit",
                PermissionCode::RoleDelete => "role:delete",
                PermissionCode::PermissionCreate => "permission:create",
                PermissionCode::PermissionEdit => "permission:edit",
                PermissionCode::PermissionDelete => "permission:delete",
                PermissionCode::PropagationCreate => "propagation:create",
                PermissionCode::PropagationDelete => "propagation:delete",
                PermissionCode::PropagationEdit => "propagation:edit",
                PermissionCode::ObservationCreate => "observation:create",
                PermissionCode::ObservationEdit => "observation:edit",
                PermissionCode::ObservationDelete => "observation:delete",
            }
        )
    }
}

pub fn hash_password(pw: &str) -> Result<String, AuthError> {
    let hasher = Argon2::default();
    Ok(hasher.hash_password(pw.as_bytes())?.to_string())
}

pub fn verify_password(pw: &str, expected_pwhash: &str) -> Result<(), AuthError> {
    let hasher = Argon2::default();
    let expected_hash =
        PasswordHash::new(expected_pwhash).map_err(|_| AuthError::InvalidPasswordHash)?;
    hasher
        .verify_password(pw.as_bytes(), &expected_hash)
        .map_err(|e| e.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD_PASSWORD: &str = "correct horse battery staple";
    const NEW_PASSWORD: &str = "Tr0ub4dor&3 parakeet";

    async fn test_user() -> (Db, User) {
        let mut db = crate::connect("sqlite::memory:", true)
            .await
            .expect("test database should connect");
        let user = User::create()
            .username("alice".to_string())
            .pwhash(hash_password(OLD_PASSWORD).expect("password should hash"))
            .exec(&mut db)
            .await
            .expect("user should be created");
        (db, user)
    }

    #[tokio::test]
    async fn weak_passwords_are_rejected_without_touching_the_hash() {
        let (mut db, mut user) = test_user().await;
        let original_hash = user.pwhash.clone();

        let error = user
            .change_password(&mut db, "password")
            .await
            .expect_err("a weak password should be rejected");
        assert!(matches!(error, ChangePasswordError::InvalidPassword(..)));

        let stored = User::get_by_id(&mut db, user.id)
            .await
            .expect("user should still exist");
        assert_eq!(stored.pwhash, original_hash);
        assert!(stored.verify_password(OLD_PASSWORD).is_ok());
    }

    #[tokio::test]
    async fn password_change_rolls_back_with_the_transaction() {
        let (mut db, mut user) = test_user().await;

        let mut txn = db.transaction().await.expect("transaction should begin");
        user.change_password(&mut txn, NEW_PASSWORD)
            .await
            .expect("a strong password should be accepted");
        // Drop without committing: the update must not be visible.
        drop(txn);

        let stored = User::get_by_id(&mut db, user.id)
            .await
            .expect("user should still exist");
        assert!(stored.verify_password(OLD_PASSWORD).is_ok());
        assert!(stored.verify_password(NEW_PASSWORD).is_err());
    }
}
