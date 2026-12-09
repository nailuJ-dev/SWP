use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const LIMIT_DEFAULT: usize = 100;
pub const LIMIT_MAX: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeoQueryTarget {
    Entity,
    Event,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqFilter {
    pub field: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bbox {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

impl Bbox {
    pub fn validate(&self) -> Result<(), GeoDslError> {
        let finite = [self.west, self.south, self.east, self.north]
            .into_iter()
            .all(f64::is_finite);
        if !finite
            || self.west < -180.0
            || self.east > 180.0
            || self.south < -90.0
            || self.north > 90.0
            || self.west >= self.east
            || self.south >= self.north
        {
            return Err(GeoDslError::InvalidBoundingBox);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SpatialScope {
    SelectedRegion,
    Bbox(Bbox),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeWindow {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncludeKind {
    History,
    Evidence,
    Documentation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayKind {
    Markers,
    Trajectory,
    Table,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeoQuery {
    pub target: GeoQueryTarget,
    pub filter: Option<EqFilter>,
    pub spatial: Option<SpatialScope>,
    pub time: Option<TimeWindow>,
    pub include: Vec<IncludeKind>,
    pub display: Vec<DisplayKind>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledQuery {
    pub ast: GeoQuery,
    pub canonical: String,
}

#[derive(Debug, Error, PartialEq)]
pub enum GeoDslError {
    #[error("query is empty")]
    Empty,
    #[error("unknown GeoDSL verb: {0}")]
    UnknownVerb(String),
    #[error("unsupported query target: {0}")]
    UnknownTarget(String),
    #[error("missing argument for clause: {0}")]
    MissingArgument(String),
    #[error("duplicate singleton clause: {0}")]
    DuplicateClause(String),
    #[error("invalid WHERE clause")]
    InvalidFilter,
    #[error("invalid bounding box")]
    InvalidBoundingBox,
    #[error("invalid time window")]
    InvalidTimeWindow,
    #[error("unsupported INCLUDE value: {0}")]
    UnknownInclude(String),
    #[error("unsupported DISPLAY value: {0}")]
    UnknownDisplay(String),
    #[error("LIMIT must be between 1 and 500")]
    InvalidLimit,
    #[error("selected_region must be resolved before execution")]
    UnresolvedSelectedRegion,
}

fn lex(input: &str) -> Result<Vec<String>, GeoDslError> {
    if input.len() > 4096 || input.chars().any(|c| c.is_control() && !c.is_whitespace()) {
        return Err(GeoDslError::InvalidFilter);
    }
    if input.trim().is_empty() {
        return Err(GeoDslError::Empty);
    }
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut quote_char = '\0';
    for ch in input.chars() {
        if quoted {
            if ch == quote_char {
                quoted = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quoted = true;
                quote_char = ch;
            }
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if quoted {
        return Err(GeoDslError::MissingArgument("closing quote".into()));
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn parse_bbox(token: &str) -> Result<SpatialScope, GeoDslError> {
    if token.eq_ignore_ascii_case("selected_region") {
        return Ok(SpatialScope::SelectedRegion);
    }
    let inner = token
        .strip_prefix("bbox(")
        .and_then(|s| s.strip_suffix(')'))
        .ok_or(GeoDslError::InvalidBoundingBox)?;
    let values = inner
        .split(',')
        .map(|v| {
            v.parse::<f64>()
                .map_err(|_| GeoDslError::InvalidBoundingBox)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if values.len() != 4 {
        return Err(GeoDslError::InvalidBoundingBox);
    }
    let bbox = Bbox {
        west: values[0],
        south: values[1],
        east: values[2],
        north: values[3],
    };
    bbox.validate()?;
    Ok(SpatialScope::Bbox(bbox))
}

fn parse_include(token: &str) -> Result<Vec<IncludeKind>, GeoDslError> {
    token
        .split(',')
        .map(|v| match v.to_ascii_lowercase().as_str() {
            "history" => Ok(IncludeKind::History),
            "evidence" => Ok(IncludeKind::Evidence),
            "documentation" => Ok(IncludeKind::Documentation),
            _ => Err(GeoDslError::UnknownInclude(v.into())),
        })
        .collect()
}

fn parse_display(token: &str) -> Result<Vec<DisplayKind>, GeoDslError> {
    token
        .split(',')
        .map(|v| match v.to_ascii_lowercase().as_str() {
            "markers" => Ok(DisplayKind::Markers),
            "trajectory" => Ok(DisplayKind::Trajectory),
            "table" => Ok(DisplayKind::Table),
            _ => Err(GeoDslError::UnknownDisplay(v.into())),
        })
        .collect()
}

pub fn compile(input: &str) -> Result<CompiledQuery, GeoDslError> {
    let tokens = lex(input)?;
    if tokens.is_empty() {
        return Err(GeoDslError::Empty);
    }
    if !tokens[0].eq_ignore_ascii_case("FIND") {
        return Err(GeoDslError::UnknownVerb(tokens[0].clone()));
    }
    let target = match tokens.get(1).map(|s| s.to_ascii_lowercase()) {
        Some(v) if v == "entity" || v == "entities" => GeoQueryTarget::Entity,
        Some(v) if v == "event" || v == "events" => GeoQueryTarget::Event,
        Some(v) => return Err(GeoDslError::UnknownTarget(v)),
        None => return Err(GeoDslError::MissingArgument("FIND".into())),
    };

    let mut query = GeoQuery {
        target,
        filter: None,
        spatial: None,
        time: None,
        include: Vec::new(),
        display: vec![DisplayKind::Markers],
        limit: LIMIT_DEFAULT,
    };
    let mut i = 2usize;
    let mut seen = std::collections::HashSet::new();
    while i < tokens.len() {
        let clause = tokens[i].to_ascii_uppercase();
        if !seen.insert(clause.clone()) {
            return Err(GeoDslError::DuplicateClause(clause));
        }
        match clause.as_str() {
            "WHERE" => {
                if query.filter.is_some() {
                    return Err(GeoDslError::DuplicateClause("WHERE".into()));
                }
                let field = tokens
                    .get(i + 1)
                    .ok_or_else(|| GeoDslError::MissingArgument("WHERE".into()))?;
                let op = tokens
                    .get(i + 2)
                    .ok_or_else(|| GeoDslError::MissingArgument("WHERE".into()))?;
                let value = tokens
                    .get(i + 3)
                    .ok_or_else(|| GeoDslError::MissingArgument("WHERE".into()))?;
                if op != "="
                    || field.is_empty()
                    || !field
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || value.trim().is_empty()
                    || value.contains(['"', '\'', '\\'])
                {
                    return Err(GeoDslError::InvalidFilter);
                }
                query.filter = Some(EqFilter {
                    field: field.clone(),
                    value: value.clone(),
                });
                i += 4;
            }
            "WITHIN" => {
                if query.spatial.is_some() {
                    return Err(GeoDslError::DuplicateClause("WITHIN".into()));
                }
                let raw = tokens
                    .get(i + 1)
                    .ok_or_else(|| GeoDslError::MissingArgument("WITHIN".into()))?;
                query.spatial = Some(parse_bbox(raw)?);
                i += 2;
            }
            "BETWEEN" => {
                if query.time.is_some() {
                    return Err(GeoDslError::DuplicateClause("BETWEEN".into()));
                }
                let start = tokens
                    .get(i + 1)
                    .ok_or_else(|| GeoDslError::MissingArgument("BETWEEN".into()))?;
                if tokens.get(i + 2).map(|s| s.eq_ignore_ascii_case("AND")) != Some(true) {
                    return Err(GeoDslError::InvalidTimeWindow);
                }
                let end = tokens
                    .get(i + 3)
                    .ok_or_else(|| GeoDslError::MissingArgument("BETWEEN".into()))?;
                let start = DateTime::parse_from_rfc3339(start)
                    .map_err(|_| GeoDslError::InvalidTimeWindow)?
                    .with_timezone(&Utc);
                let end = DateTime::parse_from_rfc3339(end)
                    .map_err(|_| GeoDslError::InvalidTimeWindow)?
                    .with_timezone(&Utc);
                if start >= end {
                    return Err(GeoDslError::InvalidTimeWindow);
                }
                query.time = Some(TimeWindow { start, end });
                i += 4;
            }
            "INCLUDE" => {
                if !query.include.is_empty() {
                    return Err(GeoDslError::DuplicateClause("INCLUDE".into()));
                }
                let raw = tokens
                    .get(i + 1)
                    .ok_or_else(|| GeoDslError::MissingArgument("INCLUDE".into()))?;
                query.include = parse_include(raw)?;
                i += 2;
            }
            "DISPLAY" => {
                let raw = tokens
                    .get(i + 1)
                    .ok_or_else(|| GeoDslError::MissingArgument("DISPLAY".into()))?;
                query.display = parse_display(raw)?;
                i += 2;
            }
            "LIMIT" => {
                let raw = tokens
                    .get(i + 1)
                    .ok_or_else(|| GeoDslError::MissingArgument("LIMIT".into()))?;
                let limit = raw
                    .parse::<usize>()
                    .map_err(|_| GeoDslError::InvalidLimit)?;
                if !(1..=LIMIT_MAX).contains(&limit) {
                    return Err(GeoDslError::InvalidLimit);
                }
                query.limit = limit;
                i += 2;
            }
            other => return Err(GeoDslError::UnknownVerb(other.into())),
        }
    }

    let canonical = canonical(&query);
    Ok(CompiledQuery {
        ast: query,
        canonical,
    })
}

fn quote_value(v: &str) -> String {
    if v.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
    {
        v.to_string()
    } else {
        format!("\"{}\"", v.replace('"', "\\\""))
    }
}

pub fn canonical(q: &GeoQuery) -> String {
    let mut out = format!(
        "FIND {}",
        match q.target {
            GeoQueryTarget::Entity => "entity",
            GeoQueryTarget::Event => "event",
        }
    );
    if let Some(f) = &q.filter {
        out.push_str(&format!(" WHERE {} = {}", f.field, quote_value(&f.value)));
    }
    if let Some(scope) = &q.spatial {
        match scope {
            SpatialScope::SelectedRegion => out.push_str(" WITHIN selected_region"),
            SpatialScope::Bbox(b) => out.push_str(&format!(
                " WITHIN bbox({},{},{},{})",
                b.west, b.south, b.east, b.north
            )),
        }
    }
    if let Some(t) = &q.time {
        out.push_str(&format!(
            " BETWEEN {} AND {}",
            t.start.to_rfc3339(),
            t.end.to_rfc3339()
        ));
    }
    if !q.include.is_empty() {
        let values = q
            .include
            .iter()
            .map(|v| match v {
                IncludeKind::History => "history",
                IncludeKind::Evidence => "evidence",
                IncludeKind::Documentation => "documentation",
            })
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&format!(" INCLUDE {values}"));
    }
    if !q.display.is_empty() {
        let values = q
            .display
            .iter()
            .map(|v| match v {
                DisplayKind::Markers => "markers",
                DisplayKind::Trajectory => "trajectory",
                DisplayKind::Table => "table",
            })
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&format!(" DISPLAY {values}"));
    }
    out.push_str(&format!(" LIMIT {}", q.limit));
    out
}

pub fn resolve_selected_region(q: &mut GeoQuery, bbox: Option<Bbox>) -> Result<(), GeoDslError> {
    if matches!(q.spatial, Some(SpatialScope::SelectedRegion)) {
        let bbox = bbox.ok_or(GeoDslError::UnresolvedSelectedRegion)?;
        bbox.validate()?;
        q.spatial = Some(SpatialScope::Bbox(bbox));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_round_trip() {
        let a = compile("FIND entity WHERE state = degraded WITHIN bbox(-2,48,-1,49) DISPLAY markers,table LIMIT 25").unwrap();
        let b = compile(&a.canonical).unwrap();
        assert_eq!(a.ast, b.ast);
        assert_eq!(a.canonical, b.canonical);
    }

    #[test]
    fn unknown_verb_fails_closed() {
        assert!(matches!(
            compile("DELETE entity"),
            Err(GeoDslError::UnknownVerb(_))
        ));
    }

    #[test]
    fn invalid_bbox_is_rejected() {
        assert_eq!(
            compile("FIND entity WITHIN bbox(4,5,3,8)"),
            Err(GeoDslError::InvalidBoundingBox)
        );
    }

    #[test]
    fn inverted_time_is_rejected() {
        assert_eq!(
            compile("FIND entity BETWEEN 2026-09-08T12:00:00Z AND 2026-09-08T11:00:00Z"),
            Err(GeoDslError::InvalidTimeWindow)
        );
    }
}

#[cfg(test)]
mod audit_regressions {
    use super::*;
    #[test]
    fn empty_quoted_input_and_duplicate_clauses_fail_without_panic() {
        assert!(compile("\"\"").is_err());
        assert!(compile("FIND entity LIMIT 1 LIMIT 2").is_err());
        assert!(compile("FIND entity DISPLAY markers DISPLAY table").is_err());
    }
}
