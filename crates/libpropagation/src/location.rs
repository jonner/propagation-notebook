use toasty::{Db, Deferred};
use uuid::Uuid;

use crate::auth::User;

/// A geographic point where observations are made.
///
/// Locations are created lazily: a user recording an observation just supplies
/// coordinates (and optionally a name), and the location record is created
/// behind the scenes so it can be offered again for future observations.
#[derive(Debug, Clone, toasty::Model)]
pub struct Location {
    #[auto]
    #[key]
    pub id: u64,

    /// An optional user-facing label, e.g. "Home nursery".
    pub name: Option<String>,

    pub latitude: f64,
    pub longitude: f64,

    /// The user who first recorded this location, used to offer it back in
    /// their "saved places" list.
    #[index]
    pub creator_id: Option<Uuid>,
    #[belongs_to(key=creator_id, references=id)]
    pub creator: Deferred<Option<User>>,

    /// When the location was last used to record an observation, so the
    /// most recently used places can be offered first. Set when the
    /// location is created and refreshed on every use.
    pub last_used_at: Option<jiff::Timestamp>,

    #[auto]
    pub created_at: jiff::Timestamp,
    #[auto]
    pub updated_at: jiff::Timestamp,
}

impl Location {
    /// Returns a label suitable for display in a list of saved places.
    pub fn label(&self) -> String {
        match &self.name {
            Some(name) if !name.is_empty() => name.clone(),
            _ => format!("{:.5}, {:.5}", self.latitude, self.longitude),
        }
    }

    /// Records that the location was just used for an observation, so it is
    /// offered first among the creator's saved places.
    pub async fn mark_used(&self, db: &mut Db) -> Result<(), toasty::Error> {
        Self::update_by_id(self.id)
            .last_used_at(Some(jiff::Timestamp::now()))
            .exec(db)
            .await?;
        Ok(())
    }

    /// Finds the user's saved locations, most recently used first, falling
    /// back to most recently created when timestamps tie.
    pub async fn list_for_creator(
        db: &mut Db,
        creator_id: Uuid,
    ) -> Result<Vec<Self>, toasty::Error> {
        Self::filter_by_creator_id(Some(creator_id))
            .order_by((
                Self::fields().last_used_at().desc(),
                Self::fields().created_at().desc(),
            ))
            .exec(db)
            .await
    }

    /// Returns the location at these exact coordinates, if one exists.
    async fn find_by_coordinates(
        db: &mut Db,
        latitude: f64,
        longitude: f64,
    ) -> Result<Option<Self>, toasty::Error> {
        Self::filter(
            Self::fields()
                .latitude()
                .eq(latitude)
                .and(Self::fields().longitude().eq(longitude)),
        )
        .first()
        .exec(db)
        .await
    }

    /// Returns a location for the given coordinates, reusing an existing
    /// location at the same point when possible.
    ///
    /// This keeps location entry low-friction: callers never need to check
    /// whether a location already exists, and repeated observations at the
    /// same point share a single location record.
    pub async fn find_or_create(
        db: &mut Db,
        latitude: f64,
        longitude: f64,
        name: Option<String>,
        creator_id: Option<Uuid>,
    ) -> Result<Self, toasty::Error> {
        if let Some(mut existing) = Self::find_by_coordinates(db, latitude, longitude).await? {
            // fill in a name if the existing location doesn't have one yet
            let name = name
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty());
            if existing.name.is_none() && name.is_some() {
                existing.name = name;
            }
            // refresh the last-used timestamp so recent places are offered
            // first
            Self::update_by_id(existing.id)
                .name(existing.name.clone())
                .last_used_at(Some(jiff::Timestamp::now()))
                .exec(db)
                .await?;
            return Ok(existing);
        }

        let name = name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty());
        Self::create()
            .latitude(latitude)
            .longitude(longitude)
            .name(name)
            .creator_id(creator_id)
            .last_used_at(Some(jiff::Timestamp::now()))
            .exec(db)
            .await
    }
}
