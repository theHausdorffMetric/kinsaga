//! Fact creation and manipulation operations.

use crate::date::DateError;
use crate::filter::{FactFilter, filter_facts};
use crate::validate::is_valid_mime_type;
use crate::{Attachment, Chronicle, ChronicleDate, Coordinates, Fact, Location};
use std::collections::HashSet;
use thiserror::Error;
use url::Url;
use uuid::Uuid;

/// Options for adding a new fact.
#[derive(Debug, Clone, Default)]
pub struct AddFactOptions {
    /// Date in ISO 8601 format
    pub date: String,
    /// Category ID
    pub category: String,
    /// Event description
    pub text: String,
    /// Other person IDs involved
    pub with: Option<Vec<String>>,
    /// Location where the event occurred
    pub location: Option<Location>,
    /// Attachments for this fact
    pub attachments: Vec<Attachment>,
    /// Whether to propagate to persons in `with`
    pub propagate: bool,
}

/// Result of adding a fact.
#[derive(Debug, Clone)]
pub struct AddFactResult {
    /// Facts that were added: (person_id, person_name, fact_id)
    pub facts_added: Vec<(String, String, String)>,
}

/// Error that can occur when adding or editing a fact.
///
/// Variants are structured so library consumers (TUI, web) can match on
/// the failure kind instead of parsing message strings.
#[derive(Debug, Error)]
pub enum FactError {
    #[error("Person '{id}' not found. Available persons: {}", .available.join(", "))]
    PersonNotFound { id: String, available: Vec<String> },

    #[error("Person '{id}' in 'with' not found. Available persons: {}", .available.join(", "))]
    WithPersonNotFound { id: String, available: Vec<String> },

    #[error("Category '{id}' not found. Available categories: {}", .available.join(", "))]
    CategoryNotFound { id: String, available: Vec<String> },

    #[error("Invalid date format '{date}': {source}")]
    InvalidDate { date: String, source: DateError },

    #[error("Implausible date '{date}': day {day} does not exist in {year}-{month:02}")]
    ImplausibleDate {
        date: String,
        year: u16,
        month: u8,
        day: u8,
    },

    #[error("Fact text cannot be empty")]
    EmptyText,

    #[error("Country is required when setting a location")]
    MissingCountry,

    #[error("Country cannot be empty")]
    EmptyCountry,

    #[error("Both latitude and longitude must be specified together")]
    IncompleteCoordinates,

    #[error(
        "Invalid GPS coordinates (lat: {lat}, lon: {lon}). Valid ranges: lat -90..90, lon -180..180"
    )]
    InvalidCoordinates { lat: f64, lon: f64 },

    #[error("Invalid MIME type '{mime}'. Expected format: type/subtype (e.g., image/jpeg)")]
    InvalidMimeType { mime: String },

    #[error("Invalid URL '{url}'. URLs must include a scheme (e.g., file://, https://, s3://)")]
    InvalidUrl { url: String },

    #[error("'with' cannot reference the fact's own person ('{id}')")]
    WithSelfReference { id: String },

    #[error("Fact with UUID '{id}' not found")]
    FactNotFound { id: String },
}

fn person_ids(chronicle: &Chronicle) -> Vec<String> {
    chronicle.persons.iter().map(|p| p.id.clone()).collect()
}

fn category_ids(chronicle: &Chronicle) -> Vec<String> {
    chronicle.categories.iter().map(|c| c.id.clone()).collect()
}

/// Validate a date string for creating or editing a fact: must both parse and
/// denote a real calendar day when day-precision is given.
fn validate_date_input(date_str: &str) -> Result<(), FactError> {
    let parsed = ChronicleDate::parse(date_str).map_err(|source| FactError::InvalidDate {
        date: date_str.to_string(),
        source,
    })?;
    if let (Some(year), Some(month), Some(day)) = (parsed.year, parsed.month, parsed.day)
        && jiff::civil::Date::new(year as i16, month as i8, day as i8).is_err()
    {
        return Err(FactError::ImplausibleDate {
            date: date_str.to_string(),
            year,
            month,
            day,
        });
    }
    Ok(())
}

/// Add a fact to a person's timeline.
///
/// If `options.propagate` is true, the fact will also be added to all persons
/// listed in `options.with`, with appropriate cross-references.
///
/// Attachment *URL* validity is the caller's contract: build attachments via
/// [`build_attachments`] to get format checking; URLs stored without it are
/// reported by `validate_chronicle` as warnings (MIME types are checked
/// here either way).
pub fn add_fact(
    chronicle: &mut Chronicle,
    person_id: &str,
    options: AddFactOptions,
) -> Result<AddFactResult, FactError> {
    let mut options = options;

    // Validate person exists
    if chronicle.find_person(person_id).is_none() {
        return Err(FactError::PersonNotFound {
            id: person_id.to_string(),
            available: person_ids(chronicle),
        });
    }

    // Validate date format and calendar plausibility
    validate_date_input(&options.date)?;

    // Validate non-empty description
    if options.text.trim().is_empty() {
        return Err(FactError::EmptyText);
    }

    // Validate category exists
    if chronicle.find_category(&options.category).is_none() {
        return Err(FactError::CategoryNotFound {
            id: options.category.clone(),
            available: category_ids(chronicle),
        });
    }

    // Validate 'with' references
    if let Some(ref mut with_ids) = options.with {
        // The fact's own person must not appear in 'with' (it would
        // self-reference and double-propagate)
        if with_ids.iter().any(|id| id == person_id) {
            return Err(FactError::WithSelfReference {
                id: person_id.to_string(),
            });
        }
        for with_id in with_ids.iter() {
            if chronicle.find_person(with_id).is_none() {
                return Err(FactError::WithPersonNotFound {
                    id: with_id.clone(),
                    available: person_ids(chronicle),
                });
            }
        }
        // Silently drop duplicate entries, preserving order
        let mut seen = HashSet::new();
        with_ids.retain(|id| seen.insert(id.clone()));
    }
    // Normalize empty 'with' to None (consistent with edit_fact)
    if options.with.as_ref().is_some_and(Vec::is_empty) {
        options.with = None;
    }

    // Validate location if present
    if let Some(ref location) = options.location {
        if location.country.trim().is_empty() {
            return Err(FactError::EmptyCountry);
        }
        if let Some(ref coords) = location.coordinates
            && !coords.is_valid()
        {
            return Err(FactError::InvalidCoordinates {
                lat: coords.lat,
                lon: coords.lon,
            });
        }
    }

    // Validate attachments
    for attachment in &options.attachments {
        if let Some(ref content_type) = attachment.content_type
            && !is_valid_mime_type(content_type)
        {
            return Err(FactError::InvalidMimeType {
                mime: content_type.clone(),
            });
        }
    }

    let mut facts_added = Vec::new();

    // Create fact for the main person
    let fact_id = Uuid::new_v4().to_string();
    let mut fact = Fact::new(&fact_id, &options.date, &options.category, &options.text);
    if let Some(ref with_ids) = options.with {
        fact = fact.with_persons(with_ids.clone());
    }
    if let Some(ref location) = options.location {
        fact = fact.with_location(location.clone());
    }
    if !options.attachments.is_empty() {
        fact = fact.with_attachments(options.attachments.clone());
    }

    // Get person name for result
    let person_name = chronicle.find_person(person_id).unwrap().name.clone();
    facts_added.push((person_id.to_string(), person_name, fact_id.clone()));

    // Add fact to main person
    let person = chronicle.find_person_mut(person_id).unwrap();
    person.facts.push(fact);

    // If propagate is enabled, create facts for 'with' persons
    if options.propagate
        && let Some(ref with_ids) = options.with
    {
        for target_id in with_ids {
            // Build the 'with' list: original person + other with persons
            let mut target_with: Vec<String> = vec![person_id.to_string()];
            for other_id in with_ids {
                if other_id != target_id {
                    target_with.push(other_id.clone());
                }
            }

            // Create fact for this person
            let target_fact_id = Uuid::new_v4().to_string();
            let mut target_fact = Fact::new(
                &target_fact_id,
                &options.date,
                &options.category,
                &options.text,
            )
            .with_persons(target_with);

            if let Some(ref location) = options.location {
                target_fact = target_fact.with_location(location.clone());
            }
            if !options.attachments.is_empty() {
                target_fact = target_fact.with_attachments(options.attachments.clone());
            }

            let target_name = chronicle.find_person(target_id).unwrap().name.clone();
            facts_added.push((target_id.clone(), target_name, target_fact_id));

            let target_person = chronicle.find_person_mut(target_id).unwrap();
            target_person.facts.push(target_fact);
        }
    }

    Ok(AddFactResult { facts_added })
}

/// A fact with source information for timeline display.
#[derive(Debug, Clone)]
pub struct TimelineFact<'a> {
    /// The fact
    pub fact: &'a Fact,
    /// If shared from another person, their name
    pub shared_from: Option<&'a str>,
}

/// Collect facts for a person's timeline, optionally including shared facts.
///
/// Returns facts sorted by date.
pub fn collect_timeline_facts<'a>(
    chronicle: &'a Chronicle,
    person_id: &str,
    filter: &FactFilter,
    include_shared: bool,
) -> Vec<TimelineFact<'a>> {
    let person = match chronicle.find_person(person_id) {
        Some(p) => p,
        None => return Vec::new(),
    };

    // Collect own facts
    let mut all_facts: Vec<TimelineFact> = filter_facts(person, filter)
        .into_iter()
        .map(|fact| TimelineFact {
            fact,
            shared_from: None,
        })
        .collect();

    // Build set of (date, category, text) for owned facts (for deduplication)
    let owned_keys: std::collections::HashSet<(&str, &str, &str)> = all_facts
        .iter()
        .map(|f| {
            (
                f.fact.date.as_str(),
                f.fact.category.as_str(),
                f.fact.text.as_str(),
            )
        })
        .collect();

    // Collect shared facts if requested
    if include_shared {
        for other_person in &chronicle.persons {
            if other_person.id == person_id {
                continue;
            }

            for fact in &other_person.facts {
                // Check if this person is in the 'with' field
                let is_shared = fact
                    .with
                    .as_ref()
                    .is_some_and(|w| w.iter().any(|id| id == person_id));

                if !is_shared {
                    continue;
                }

                // Skip if this fact duplicates an owned fact
                let key = (
                    fact.date.as_str(),
                    fact.category.as_str(),
                    fact.text.as_str(),
                );
                if owned_keys.contains(&key) {
                    continue;
                }

                // Apply filters
                if !filter.matches(fact) {
                    continue;
                }

                all_facts.push(TimelineFact {
                    fact,
                    shared_from: Some(&other_person.name),
                });
            }
        }
    }

    // Sort by date (unparseable dates last, same order as sort_facts_by_date)
    all_facts.sort_by(|a, b| crate::date::cmp_date_strings(&a.fact.date, &b.fact.date));

    all_facts
}

/// Build a location from optional components.
///
/// Rejects partial/inconsistent inputs rather than dropping them silently:
/// specifying `place`, `lat`, or `lon` without `country` returns
/// [`FactError::MissingCountry`], specifying only one of `lat`/`lon` returns
/// [`FactError::IncompleteCoordinates`], and an empty `country` returns
/// [`FactError::EmptyCountry`].
pub fn build_location(
    country: Option<String>,
    place: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
) -> Result<Option<Location>, FactError> {
    let Some(country_name) = country else {
        if place.is_some() || lat.is_some() || lon.is_some() {
            return Err(FactError::MissingCountry);
        }
        return Ok(None);
    };

    if country_name.trim().is_empty() {
        return Err(FactError::EmptyCountry);
    }

    let mut loc = Location::new(country_name);
    if let Some(place_name) = place {
        loc = loc.with_place(place_name);
    }
    match (lat, lon) {
        (Some(lat_val), Some(lon_val)) => {
            let coords = Coordinates::new(lat_val, lon_val);
            if !coords.is_valid() {
                return Err(FactError::InvalidCoordinates {
                    lat: lat_val,
                    lon: lon_val,
                });
            }
            loc = loc.with_coordinates(coords);
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(FactError::IncompleteCoordinates);
        }
        (None, None) => {}
    }
    Ok(Some(loc))
}

/// Parse attachment URLs and build attachment objects.
pub fn build_attachments(
    urls: Option<Vec<String>>,
    content_type: Option<String>,
    title: Option<String>,
) -> Result<Vec<Attachment>, FactError> {
    let Some(url_strings) = urls else {
        return Ok(Vec::new());
    };

    let mut attachments = Vec::new();
    for url_str in url_strings {
        // Validate the URL format but store the raw string (see model::Attachment)
        Url::parse(&url_str).map_err(|_| FactError::InvalidUrl {
            url: url_str.clone(),
        })?;

        let mut attachment = Attachment::new(url_str);
        if let Some(ref ct) = content_type {
            if !is_valid_mime_type(ct) {
                return Err(FactError::InvalidMimeType { mime: ct.clone() });
            }
            attachment = attachment.with_content_type(ct);
        }
        if let Some(ref t) = title {
            attachment = attachment.with_title(t);
        }
        attachments.push(attachment);
    }

    Ok(attachments)
}

// ============================================================================
// Edit Fact
// ============================================================================

/// How to update the 'with' field.
#[derive(Debug, Clone)]
pub enum WithUpdate {
    /// Replace with new list of person IDs
    Replace(Vec<String>),
    /// Clear all 'with' references
    Clear,
}

/// How to update the location field.
#[derive(Debug, Clone)]
pub enum LocationUpdate {
    /// Set or replace the location wholesale
    Set(Location),
    /// Partially update the existing location (unset fields keep current values).
    ///
    /// If the fact currently has no location, `country` must be `Some`.
    /// If only one of `lat`/`lon` is provided and the fact has no existing
    /// coordinates, returns [`FactError::IncompleteCoordinates`].
    Patch {
        country: Option<String>,
        place: Option<String>,
        lat: Option<f64>,
        lon: Option<f64>,
    },
    /// Remove the location entirely
    Clear,
}

/// How to update attachments.
#[derive(Debug, Clone)]
pub enum AttachmentUpdate {
    /// Add new attachments
    Add(Vec<Attachment>),
    /// Remove attachments by URL
    Remove(Vec<String>),
    /// Clear all attachments
    Clear,
}

/// Options for editing an existing fact.
#[derive(Debug, Clone, Default)]
pub struct EditFactOptions {
    /// New date (if Some, replaces existing)
    pub date: Option<String>,
    /// New category ID (if Some, replaces existing)
    pub category: Option<String>,
    /// New text (if Some, replaces existing)
    pub text: Option<String>,
    /// Update to 'with' field
    pub with: Option<WithUpdate>,
    /// Update to location
    pub location: Option<LocationUpdate>,
    /// Update to attachments
    pub attachments: Option<AttachmentUpdate>,
}

/// Result of editing a fact.
#[derive(Debug, Clone)]
pub struct EditFactResult {
    /// Person ID who owns the fact
    pub person_id: String,
    /// Person's display name
    pub person_name: String,
    /// The edited fact's ID
    pub fact_id: String,
}

/// Find a fact by UUID across all persons.
/// Returns (person_index, fact_index) if found.
fn find_fact_by_id(chronicle: &Chronicle, fact_id: &str) -> Option<(usize, usize)> {
    for (person_idx, person) in chronicle.persons.iter().enumerate() {
        for (fact_idx, fact) in person.facts.iter().enumerate() {
            if fact.id == fact_id {
                return Some((person_idx, fact_idx));
            }
        }
    }
    None
}

/// Result of removing a fact.
#[derive(Debug)]
pub struct RemoveFactResult {
    /// Person ID who owned the fact
    pub person_id: String,
    /// Person's display name
    pub person_name: String,
    /// The removed fact
    pub fact: Fact,
}

/// Remove a fact by UUID.
pub fn remove_fact(
    chronicle: &mut Chronicle,
    fact_id: &str,
) -> Result<RemoveFactResult, FactError> {
    let (person_idx, fact_idx) =
        find_fact_by_id(chronicle, fact_id).ok_or_else(|| FactError::FactNotFound {
            id: fact_id.to_string(),
        })?;
    let person_id = chronicle.persons[person_idx].id.clone();
    let person_name = chronicle.persons[person_idx].name.clone();
    let fact = chronicle.persons[person_idx].facts.remove(fact_idx);
    Ok(RemoveFactResult {
        person_id,
        person_name,
        fact,
    })
}

/// Edit an existing fact by UUID.
///
/// Finds the fact across all persons and applies the specified updates.
/// Only fields with Some values are modified.
///
/// As with [`add_fact`], attachment URL validity in
/// [`AttachmentUpdate::Add`] is the caller's contract — use
/// [`build_attachments`] for format checking.
pub fn edit_fact(
    chronicle: &mut Chronicle,
    fact_id: &str,
    options: EditFactOptions,
) -> Result<EditFactResult, FactError> {
    // Find the fact
    let (person_idx, fact_idx) =
        find_fact_by_id(chronicle, fact_id).ok_or_else(|| FactError::FactNotFound {
            id: fact_id.to_string(),
        })?;

    // Validate new date if provided
    if let Some(ref date) = options.date {
        validate_date_input(date)?;
    }

    // Validate new text if provided
    if let Some(ref text) = options.text
        && text.trim().is_empty()
    {
        return Err(FactError::EmptyText);
    }

    // Validate new category if provided
    if let Some(ref category) = options.category
        && chronicle.find_category(category).is_none()
    {
        return Err(FactError::CategoryNotFound {
            id: category.clone(),
            available: category_ids(chronicle),
        });
    }

    // Validate 'with' references if provided
    if let Some(WithUpdate::Replace(ref with_ids)) = options.with {
        let owner_id = &chronicle.persons[person_idx].id;
        if with_ids.iter().any(|id| id == owner_id) {
            return Err(FactError::WithSelfReference {
                id: owner_id.clone(),
            });
        }
        for with_id in with_ids {
            if chronicle.find_person(with_id).is_none() {
                return Err(FactError::WithPersonNotFound {
                    id: with_id.clone(),
                    available: person_ids(chronicle),
                });
            }
        }
    }

    // Resolve and validate location update before mutating the fact
    let resolved_location: Option<Option<Location>> = match options.location {
        Some(LocationUpdate::Set(location)) => {
            if location.country.trim().is_empty() {
                return Err(FactError::EmptyCountry);
            }
            if let Some(ref coords) = location.coordinates
                && !coords.is_valid()
            {
                return Err(FactError::InvalidCoordinates {
                    lat: coords.lat,
                    lon: coords.lon,
                });
            }
            Some(Some(location))
        }
        Some(LocationUpdate::Patch {
            country,
            place,
            lat,
            lon,
        }) => {
            let existing = chronicle.persons[person_idx].facts[fact_idx]
                .location
                .as_ref();
            let base_country = country
                .or_else(|| existing.map(|l| l.country.clone()))
                .ok_or(FactError::MissingCountry)?;
            if base_country.trim().is_empty() {
                return Err(FactError::EmptyCountry);
            }
            let mut loc = Location::new(base_country);
            if let Some(p) = place.or_else(|| existing.and_then(|l| l.place.clone())) {
                loc = loc.with_place(p);
            }
            let existing_coords = existing.and_then(|l| l.coordinates.as_ref());
            if lat.is_some() || lon.is_some() {
                let lat_val = lat
                    .or_else(|| existing_coords.map(|c| c.lat))
                    .ok_or(FactError::IncompleteCoordinates)?;
                let lon_val = lon
                    .or_else(|| existing_coords.map(|c| c.lon))
                    .ok_or(FactError::IncompleteCoordinates)?;
                let coords = Coordinates::new(lat_val, lon_val);
                if !coords.is_valid() {
                    return Err(FactError::InvalidCoordinates {
                        lat: coords.lat,
                        lon: coords.lon,
                    });
                }
                loc = loc.with_coordinates(coords);
            } else if let Some(coords) = existing_coords {
                loc = loc.with_coordinates(coords.clone());
            }
            Some(Some(loc))
        }
        Some(LocationUpdate::Clear) => Some(None),
        None => None,
    };

    // Validate attachments if adding
    if let Some(AttachmentUpdate::Add(ref attachments)) = options.attachments {
        for attachment in attachments {
            if let Some(ref content_type) = attachment.content_type
                && !is_valid_mime_type(content_type)
            {
                return Err(FactError::InvalidMimeType {
                    mime: content_type.clone(),
                });
            }
        }
    }

    // Get person info for result
    let person_id = chronicle.persons[person_idx].id.clone();
    let person_name = chronicle.persons[person_idx].name.clone();

    // Apply updates
    let fact = &mut chronicle.persons[person_idx].facts[fact_idx];

    if let Some(date) = options.date {
        fact.date = date;
    }

    if let Some(category) = options.category {
        fact.category = category;
    }

    if let Some(text) = options.text {
        fact.text = text;
    }

    match options.with {
        Some(WithUpdate::Replace(with_ids)) => {
            // Drop duplicate entries, preserving order
            let mut seen = HashSet::new();
            let with_ids: Vec<String> = with_ids
                .into_iter()
                .filter(|id| seen.insert(id.clone()))
                .collect();
            fact.with = if with_ids.is_empty() {
                None
            } else {
                Some(with_ids)
            };
        }
        Some(WithUpdate::Clear) => {
            fact.with = None;
        }
        None => {}
    }

    if let Some(location) = resolved_location {
        fact.location = location;
    }

    match options.attachments {
        Some(AttachmentUpdate::Add(new_attachments)) => {
            fact.attachments.extend(new_attachments);
        }
        Some(AttachmentUpdate::Remove(urls_to_remove)) => {
            fact.attachments
                .retain(|a| !urls_to_remove.contains(&a.url));
        }
        Some(AttachmentUpdate::Clear) => {
            fact.attachments.clear();
        }
        None => {}
    }

    Ok(EditFactResult {
        person_id,
        person_name,
        fact_id: fact_id.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Category, Person};

    fn create_test_chronicle() -> Chronicle {
        let mut chronicle = Chronicle::new("1.0");
        chronicle.categories.push(Category::new("family", "Family"));
        chronicle.categories.push(Category::new("travel", "Travel"));

        let mut alice = Person::new("alice", "Alice Smith");
        alice
            .facts
            .push(Fact::new("uuid-1", "2020-01-01", "family", "Test event"));
        chronicle.persons.push(alice);

        let bob = Person::new("bob", "Bob Johnson");
        chronicle.persons.push(bob);

        chronicle
    }

    #[test]
    fn test_add_fact_basic() {
        let mut chronicle = create_test_chronicle();

        let options = AddFactOptions {
            date: "2021-06-15".to_string(),
            category: "family".to_string(),
            text: "New event".to_string(),
            ..Default::default()
        };

        let result = add_fact(&mut chronicle, "alice", options).unwrap();

        assert_eq!(result.facts_added.len(), 1);
        assert_eq!(chronicle.find_person("alice").unwrap().facts.len(), 2);
    }

    #[test]
    fn test_add_fact_with_propagate() {
        let mut chronicle = create_test_chronicle();

        let options = AddFactOptions {
            date: "2021-06-15".to_string(),
            category: "family".to_string(),
            text: "Shared event".to_string(),
            with: Some(vec!["bob".to_string()]),
            propagate: true,
            ..Default::default()
        };

        let result = add_fact(&mut chronicle, "alice", options).unwrap();

        assert_eq!(result.facts_added.len(), 2);
        assert_eq!(chronicle.find_person("alice").unwrap().facts.len(), 2);
        assert_eq!(chronicle.find_person("bob").unwrap().facts.len(), 1);
    }

    #[test]
    fn test_add_fact_with_self_reference_rejected() {
        let mut chronicle = create_test_chronicle();

        let options = AddFactOptions {
            date: "2021".to_string(),
            category: "family".to_string(),
            text: "Event".to_string(),
            with: Some(vec!["alice".to_string()]),
            ..Default::default()
        };

        let result = add_fact(&mut chronicle, "alice", options);
        assert!(matches!(
            result.unwrap_err(),
            FactError::WithSelfReference { .. }
        ));
    }

    #[test]
    fn test_add_fact_with_duplicates_deduped() {
        let mut chronicle = create_test_chronicle();

        let options = AddFactOptions {
            date: "2021".to_string(),
            category: "family".to_string(),
            text: "Shared event".to_string(),
            with: Some(vec!["bob".to_string(), "bob".to_string()]),
            propagate: true,
            ..Default::default()
        };

        let result = add_fact(&mut chronicle, "alice", options).unwrap();

        // bob receives exactly one propagated fact, not two
        assert_eq!(result.facts_added.len(), 2);
        assert_eq!(chronicle.find_person("bob").unwrap().facts.len(), 1);
        // alice's fact lists bob once
        let alice_fact = chronicle
            .find_person("alice")
            .unwrap()
            .facts
            .last()
            .unwrap();
        assert_eq!(alice_fact.with, Some(vec!["bob".to_string()]));
    }

    #[test]
    fn test_edit_fact_with_self_reference_rejected() {
        let mut chronicle = create_test_chronicle();

        let result = edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                with: Some(WithUpdate::Replace(vec!["alice".to_string()])),
                ..Default::default()
            },
        );

        assert!(matches!(
            result.unwrap_err(),
            FactError::WithSelfReference { .. }
        ));
    }

    #[test]
    fn test_add_fact_invalid_person() {
        let mut chronicle = create_test_chronicle();

        let options = AddFactOptions {
            date: "2021-06-15".to_string(),
            category: "family".to_string(),
            text: "Test".to_string(),
            ..Default::default()
        };

        let result = add_fact(&mut chronicle, "unknown", options);
        assert!(result.is_err());
    }

    #[test]
    fn test_add_fact_invalid_category() {
        let mut chronicle = create_test_chronicle();

        let options = AddFactOptions {
            date: "2021-06-15".to_string(),
            category: "unknown".to_string(),
            text: "Test".to_string(),
            ..Default::default()
        };

        let result = add_fact(&mut chronicle, "alice", options);
        assert!(result.is_err());
    }

    #[test]
    fn test_add_fact_with_location() {
        let mut chronicle = create_test_chronicle();

        let options = AddFactOptions {
            date: "2021-06-15".to_string(),
            category: "travel".to_string(),
            text: "Trip".to_string(),
            location: Some(
                Location::new("France")
                    .with_place("Eiffel Tower, Paris")
                    .with_coordinates(Coordinates::new(48.8566, 2.3522)),
            ),
            ..Default::default()
        };

        let result = add_fact(&mut chronicle, "alice", options).unwrap();
        assert_eq!(result.facts_added.len(), 1);

        let fact = &chronicle.find_person("alice").unwrap().facts[1];
        assert!(fact.location.is_some());
        assert_eq!(fact.location.as_ref().unwrap().country, "France");
    }

    #[test]
    fn test_collect_timeline_facts() {
        let mut chronicle = create_test_chronicle();

        // Add a fact from bob with alice
        let bob = chronicle.find_person_mut("bob").unwrap();
        bob.facts.push(
            Fact::new("uuid-2", "2020-06-15", "family", "Shared from Bob")
                .with_persons(vec!["alice".to_string()]),
        );

        let filter = FactFilter::new();
        let facts = collect_timeline_facts(&chronicle, "alice", &filter, true);

        assert_eq!(facts.len(), 2);
        // One shared fact from Bob
        assert!(facts.iter().any(|f| f.shared_from.is_some()));
    }

    #[test]
    fn test_build_location() {
        let loc = build_location(
            Some("France".to_string()),
            Some("Paris".to_string()),
            Some(48.8566),
            Some(2.3522),
        )
        .unwrap();

        assert!(loc.is_some());
        let loc = loc.unwrap();
        assert_eq!(loc.country, "France");
        assert_eq!(loc.place, Some("Paris".to_string()));
        assert!(loc.coordinates.is_some());
    }

    #[test]
    fn test_build_location_invalid_coords() {
        let result = build_location(
            Some("Test".to_string()),
            None,
            Some(100.0), // Invalid
            Some(0.0),
        );

        assert!(result.is_err());
    }

    #[test]
    fn test_build_attachments() {
        let attachments = build_attachments(
            Some(vec!["https://example.com/photo.jpg".to_string()]),
            Some("image/jpeg".to_string()),
            Some("My Photo".to_string()),
        )
        .unwrap();

        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].content_type, Some("image/jpeg".to_string()));
        assert_eq!(attachments[0].title, Some("My Photo".to_string()));
    }

    // ========================================================================
    // Edit Fact Tests
    // ========================================================================

    #[test]
    fn test_edit_fact_date() {
        let mut chronicle = create_test_chronicle();

        let result = edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                date: Some("2021-06-15".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(result.person_id, "alice");
        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.date, "2021-06-15");
        assert_eq!(fact.text, "Test event"); // unchanged
    }

    #[test]
    fn test_edit_fact_text() {
        let mut chronicle = create_test_chronicle();

        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                text: Some("Updated text".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.text, "Updated text");
        assert_eq!(fact.date, "2020-01-01"); // unchanged
    }

    #[test]
    fn test_edit_fact_category() {
        let mut chronicle = create_test_chronicle();

        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                category: Some("travel".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.category, "travel");
    }

    #[test]
    fn test_edit_fact_location_set() {
        let mut chronicle = create_test_chronicle();

        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                location: Some(LocationUpdate::Set(
                    Location::new("France").with_place("Paris"),
                )),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert!(fact.location.is_some());
        assert_eq!(fact.location.as_ref().unwrap().country, "France");
    }

    #[test]
    fn test_edit_fact_location_clear() {
        let mut chronicle = create_test_chronicle();

        // First set a location
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                location: Some(LocationUpdate::Set(Location::new("France"))),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            chronicle.find_person("alice").unwrap().facts[0]
                .location
                .is_some()
        );

        // Then clear it
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                location: Some(LocationUpdate::Clear),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert!(fact.location.is_none());
    }

    #[test]
    fn test_edit_fact_with_replace() {
        let mut chronicle = create_test_chronicle();

        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                with: Some(WithUpdate::Replace(vec!["bob".to_string()])),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.with, Some(vec!["bob".to_string()]));
    }

    #[test]
    fn test_edit_fact_with_clear() {
        let mut chronicle = create_test_chronicle();

        // First set a 'with'
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                with: Some(WithUpdate::Replace(vec!["bob".to_string()])),
                ..Default::default()
            },
        )
        .unwrap();

        // Then clear it
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                with: Some(WithUpdate::Clear),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert!(fact.with.is_none());
    }

    #[test]
    fn test_edit_fact_not_found() {
        let mut chronicle = create_test_chronicle();

        let result = edit_fact(
            &mut chronicle,
            "nonexistent-uuid",
            EditFactOptions {
                text: Some("New text".to_string()),
                ..Default::default()
            },
        );

        assert!(matches!(
            result.unwrap_err(),
            FactError::FactNotFound { .. }
        ));
    }

    #[test]
    fn test_edit_fact_invalid_category() {
        let mut chronicle = create_test_chronicle();

        let result = edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                category: Some("nonexistent".to_string()),
                ..Default::default()
            },
        );

        assert!(matches!(
            result.unwrap_err(),
            FactError::CategoryNotFound { .. }
        ));
    }

    #[test]
    fn test_edit_fact_multiple_fields() {
        let mut chronicle = create_test_chronicle();

        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                date: Some("2022-01-01".to_string()),
                text: Some("Completely updated".to_string()),
                category: Some("travel".to_string()),
                location: Some(LocationUpdate::Set(
                    Location::new("Japan").with_place("Tokyo"),
                )),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.date, "2022-01-01");
        assert_eq!(fact.text, "Completely updated");
        assert_eq!(fact.category, "travel");
        assert_eq!(fact.location.as_ref().unwrap().country, "Japan");
    }

    #[test]
    fn test_edit_fact_attachments_add() {
        let mut chronicle = create_test_chronicle();

        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                attachments: Some(AttachmentUpdate::Add(vec![Attachment::new(
                    "https://example.com/photo.jpg",
                )])),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.attachments.len(), 1);
    }

    #[test]
    fn test_edit_fact_attachments_remove() {
        let mut chronicle = create_test_chronicle();

        // First add an attachment
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                attachments: Some(AttachmentUpdate::Add(vec![Attachment::new(
                    "https://example.com/photo.jpg",
                )])),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            chronicle.find_person("alice").unwrap().facts[0]
                .attachments
                .len(),
            1
        );

        // Then remove it
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                attachments: Some(AttachmentUpdate::Remove(vec![
                    "https://example.com/photo.jpg".to_string(),
                ])),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.attachments.len(), 0);
    }

    #[test]
    fn test_edit_fact_attachments_clear() {
        let mut chronicle = create_test_chronicle();

        // Add two attachments
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                attachments: Some(AttachmentUpdate::Add(vec![
                    Attachment::new("https://example.com/photo1.jpg"),
                    Attachment::new("https://example.com/photo2.jpg"),
                ])),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            chronicle.find_person("alice").unwrap().facts[0]
                .attachments
                .len(),
            2
        );

        // Clear all
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                attachments: Some(AttachmentUpdate::Clear),
                ..Default::default()
            },
        )
        .unwrap();

        let fact = &chronicle.find_person("alice").unwrap().facts[0];
        assert_eq!(fact.attachments.len(), 0);
    }

    #[test]
    fn test_add_and_edit_fact_reject_empty_text_and_implausible_date() {
        let mut chronicle = create_test_chronicle();

        let empty_text = add_fact(
            &mut chronicle,
            "alice",
            AddFactOptions {
                date: "2021-06-15".to_string(),
                category: "family".to_string(),
                text: "   ".to_string(),
                ..Default::default()
            },
        );
        assert!(matches!(empty_text, Err(FactError::EmptyText)));

        let bad_day = add_fact(
            &mut chronicle,
            "alice",
            AddFactOptions {
                date: "2023-02-31".to_string(),
                category: "family".to_string(),
                text: "Impossible day".to_string(),
                ..Default::default()
            },
        );
        assert!(matches!(bad_day, Err(FactError::ImplausibleDate { .. })));

        let edit_empty = edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                text: Some("".to_string()),
                ..Default::default()
            },
        );
        assert!(matches!(edit_empty, Err(FactError::EmptyText)));

        let edit_bad_day = edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                date: Some("2023-04-31".to_string()),
                ..Default::default()
            },
        );
        assert!(matches!(
            edit_bad_day,
            Err(FactError::ImplausibleDate { .. })
        ));
    }

    #[test]
    fn test_add_fact_normalizes_empty_with_to_none() {
        let mut chronicle = create_test_chronicle();

        add_fact(
            &mut chronicle,
            "alice",
            AddFactOptions {
                date: "2021".to_string(),
                category: "family".to_string(),
                text: "Solo event".to_string(),
                with: Some(vec![]),
                ..Default::default()
            },
        )
        .unwrap();

        let added = chronicle
            .find_person("alice")
            .unwrap()
            .facts
            .last()
            .unwrap();
        assert!(added.with.is_none());
    }

    #[test]
    fn test_build_location_rejects_partial_or_empty_inputs() {
        assert!(matches!(
            build_location(None, Some("Paris".to_string()), None, None),
            Err(FactError::MissingCountry)
        ));
        assert!(matches!(
            build_location(Some("   ".to_string()), None, None, None),
            Err(FactError::EmptyCountry)
        ));
        assert!(matches!(
            build_location(Some("France".to_string()), None, Some(48.8), None),
            Err(FactError::IncompleteCoordinates)
        ));
        assert!(matches!(
            build_location(Some("France".to_string()), None, None, Some(2.3)),
            Err(FactError::IncompleteCoordinates)
        ));
    }

    #[test]
    fn test_edit_fact_location_patch_preserves_existing_and_reports_not_found_first() {
        let mut chronicle = create_test_chronicle();

        // Missing UUID must report FactNotFound, not MissingCountry
        let missing = edit_fact(
            &mut chronicle,
            "does-not-exist",
            EditFactOptions {
                location: Some(LocationUpdate::Patch {
                    country: None,
                    place: Some("Lyon".to_string()),
                    lat: None,
                    lon: None,
                }),
                ..Default::default()
            },
        );
        assert!(matches!(missing, Err(FactError::FactNotFound { .. })));

        // Patching a fact with no location requires country
        let no_country = edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                location: Some(LocationUpdate::Patch {
                    country: None,
                    place: Some("Lyon".to_string()),
                    lat: None,
                    lon: None,
                }),
                ..Default::default()
            },
        );
        assert!(matches!(no_country, Err(FactError::MissingCountry)));

        // Set initial location with coords, then patch only place and only lat
        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                location: Some(LocationUpdate::Patch {
                    country: Some("France".to_string()),
                    place: Some("Paris".to_string()),
                    lat: Some(48.8566),
                    lon: Some(2.3522),
                }),
                ..Default::default()
            },
        )
        .unwrap();

        edit_fact(
            &mut chronicle,
            "uuid-1",
            EditFactOptions {
                location: Some(LocationUpdate::Patch {
                    country: None,
                    place: Some("Versailles".to_string()),
                    lat: Some(48.8049),
                    lon: None,
                }),
                ..Default::default()
            },
        )
        .unwrap();

        let loc = chronicle.find_person("alice").unwrap().facts[0]
            .location
            .as_ref()
            .unwrap();
        assert_eq!(loc.country, "France");
        assert_eq!(loc.place.as_deref(), Some("Versailles"));
        let coords = loc.coordinates.as_ref().unwrap();
        assert!((coords.lat - 48.8049).abs() < 1e-6);
        assert!((coords.lon - 2.3522).abs() < 1e-6);
    }
}
