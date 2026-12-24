//! Column filters: what the user can ask of one column, and which rows pass.

use crate::model::{Issue, Row, Snapshot};
use objc2_foundation::{
    NSMatchingOptions, NSRange, NSRegularExpression, NSRegularExpressionOptions, NSString,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Id,
    Title,
    Status,
    Priority,
    Sprint,
    Type,
    Assignee,
    Labels,
    Step,
    Started,
    Time,
}

impl Column {
    /// Table columns first, then the fields only the inspector shows.
    pub const ALL: [Column; 11] = [
        Column::Id,
        Column::Title,
        Column::Status,
        Column::Priority,
        Column::Sprint,
        Column::Type,
        Column::Assignee,
        Column::Labels,
        Column::Step,
        Column::Started,
        Column::Time,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Column::Id => "ID",
            Column::Title => "Title",
            Column::Status => "Status",
            Column::Priority => "Priority",
            Column::Sprint => "Sprint",
            Column::Type => "Type",
            Column::Assignee => "Assignee",
            Column::Labels => "Labels",
            Column::Step => "Step",
            Column::Started => "Started",
            Column::Time => "Time",
        }
    }

    /// The column behind a table column identifier.
    pub fn of_table(identifier: &str) -> Option<Column> {
        Some(match identifier {
            "id" => Column::Id,
            "title" => Column::Title,
            "status" => Column::Status,
            "priority" => Column::Priority,
            "sprint" => Column::Sprint,
            "queue" => Column::Step,
            "started" => Column::Started,
            "elapsed" => Column::Time,
            _ => return None,
        })
    }

    /// Columns with a known set of values, picked from a list. Their `is` and
    /// `is not` take several values at once.
    pub fn choosable(self) -> bool {
        matches!(
            self,
            Column::Status
                | Column::Priority
                | Column::Sprint
                | Column::Type
                | Column::Assignee
                | Column::Labels
        )
    }

    /// The values the project offers for a choosable column.
    pub fn values(self, snapshot: &Snapshot) -> Vec<String> {
        let used = |read: fn(&Issue) -> &[String]| {
            let mut list: Vec<String> = snapshot.issues.iter().flat_map(read).cloned().collect();
            list.sort();
            list.dedup();
            list
        };
        match self {
            Column::Status => ["open", "in_progress", "blocked", "deferred", "closed"]
                .map(String::from)
                .to_vec(),
            Column::Priority => (0..5).map(|p| p.to_string()).collect(),
            Column::Sprint => snapshot
                .sprints()
                .iter()
                .map(|s| s.label.trim_start_matches("sprint-").to_string())
                .collect(),
            Column::Type => used(|i| std::slice::from_ref(&i.issue_type)),
            Column::Assignee => used(|i| std::slice::from_ref(&i.assignee))
                .into_iter()
                .filter(|a| !a.is_empty())
                .collect(),
            Column::Labels => used(|i| &i.labels)
                .into_iter()
                .filter(|l| !l.starts_with("sprint-"))
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn operators(self) -> &'static [Operator] {
        use Operator::*;
        match self {
            Column::Priority | Column::Step | Column::Time => {
                &[Is, IsNot, Less, AtMost, More, AtLeast]
            }
            Column::Started => &[Contains, More, Less, Regex],
            _ if self.choosable() => &[Is, IsNot],
            _ => &[Contains, Is, IsNot, Regex],
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Column::Priority => "0 to 4, or P1",
            Column::Time => "minutes, or 2h, 3d",
            Column::Step => "a step number",
            Column::Started => "a date: 2026-12-01",
            Column::Status => "open, in_progress, blocked, closed, deferred",
            _ => "text",
        }
    }

    fn text(self, snapshot: &Snapshot, issue: &Issue) -> String {
        match self {
            Column::Id => issue.id.clone(),
            Column::Title => issue.title.clone(),
            Column::Status if snapshot.is_blocked(&issue.id) => "blocked".into(),
            Column::Status => issue.status.clone(),
            Column::Sprint => Snapshot::sprint_names(issue),
            Column::Type => issue.issue_type.clone(),
            Column::Assignee => issue.assignee.clone(),
            Column::Labels => issue.labels.join(" "),
            Column::Started => issue.started_at.chars().take(10).collect(),
            Column::Priority | Column::Step | Column::Time => String::new(),
        }
    }

    fn number(self, snapshot: &Snapshot, issue: &Issue, now: i64) -> Option<i64> {
        match self {
            Column::Priority => Some(issue.priority),
            Column::Step => snapshot.step(&issue.id).map(|s| s.step as i64),
            Column::Time => issue.elapsed(now).map(|seconds| seconds / 60),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Contains,
    Is,
    IsNot,
    Regex,
    Less,
    AtMost,
    More,
    AtLeast,
}

impl Operator {
    pub fn title(self) -> &'static str {
        match self {
            Operator::Contains => "contains",
            Operator::Is => "is",
            Operator::IsNot => "is not",
            Operator::Regex => "matches regex",
            Operator::Less => "<",
            Operator::AtMost => "≤",
            Operator::More => ">",
            Operator::AtLeast => "≥",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub column: Column,
    pub operator: Operator,
    pub value: String,
}

/// "P2", "90", "2h" or "3d" as a number; durations count in minutes.
fn number(column: Column, text: &str) -> Option<i64> {
    let text = text.trim().to_ascii_lowercase();
    match column {
        Column::Priority => text.strip_prefix('p').unwrap_or(&text).parse().ok(),
        Column::Time => {
            let (digits, factor) = match text.chars().last()? {
                'd' => (&text[..text.len() - 1], 24 * 60),
                'h' => (&text[..text.len() - 1], 60),
                'm' => (&text[..text.len() - 1], 1),
                _ => (text.as_str(), 1),
            };
            digits.trim().parse::<i64>().ok().map(|n| n * factor)
        }
        _ => text.parse().ok(),
    }
}

fn expression(pattern: &str) -> Option<objc2::rc::Retained<NSRegularExpression>> {
    NSRegularExpression::regularExpressionWithPattern_options_error(
        &NSString::from_str(pattern),
        NSRegularExpressionOptions::CaseInsensitive,
    )
    .ok()
}

impl Rule {
    pub fn new(column: Column, operator: Operator, value: &str) -> Rule {
        Rule {
            column,
            operator,
            value: value.trim().to_string(),
        }
    }

    /// The single values of a rule that allows several.
    pub fn choices(&self) -> Vec<&str> {
        self.value
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect()
    }

    /// Adds the value, or takes it away when the rule already has it.
    pub fn toggle(&mut self, value: &str) {
        let mut list = self.choices();
        match list.iter().position(|v| *v == value) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(value),
        }
        self.value = list.join(", ");
    }

    /// Why the rule cannot be applied yet.
    pub fn problem(&self) -> Option<String> {
        let numeric = matches!(self.column, Column::Priority | Column::Step | Column::Time);
        if self.value.is_empty() {
            Some("Enter a value to filter by.".into())
        } else if numeric
            && self
                .choices()
                .iter()
                .any(|v| number(self.column, v).is_none())
        {
            Some(format!("Expected {}.", self.column.hint()))
        } else if self.operator == Operator::Regex && expression(&self.value).is_none() {
            Some("The regular expression is not valid.".into())
        } else {
            None
        }
    }

    pub fn matches(&self, snapshot: &Snapshot, issue: &Issue, now: i64) -> bool {
        use Operator::*;
        // A filter still being typed hides nothing.
        if self.problem().is_some() {
            return true;
        }
        if matches!(self.operator, Is | IsNot) && self.column.choosable() {
            return self.any(snapshot, issue) == (self.operator == Is);
        }
        if let Some(wanted) = number(self.column, &self.value)
            && matches!(self.column, Column::Priority | Column::Step | Column::Time)
        {
            let Some(actual) = self.column.number(snapshot, issue, now) else {
                return self.operator == IsNot;
            };
            return match self.operator {
                Is | Contains => actual == wanted,
                IsNot => actual != wanted,
                Less => actual < wanted,
                AtMost => actual <= wanted,
                More => actual > wanted,
                AtLeast => actual >= wanted,
                Regex => false,
            };
        }
        let text = self.column.text(snapshot, issue);
        let lower = text.to_lowercase();
        let wanted = self.value.to_lowercase();
        let equals = || lower == wanted;
        match self.operator {
            Contains => lower.contains(&wanted),
            Is => equals(),
            IsNot => !equals(),
            Regex => expression(&self.value).is_some_and(|re| {
                let string = NSString::from_str(&text);
                let range = NSRange::new(0, string.length());
                re.numberOfMatchesInString_options_range(&string, NSMatchingOptions::empty(), range)
                    > 0
            }),
            // Dates are ISO text, so they order as text.
            More => !lower.is_empty() && lower > wanted,
            Less => !lower.is_empty() && lower < wanted,
            AtMost => !lower.is_empty() && lower <= wanted,
            AtLeast => lower >= wanted,
        }
    }
}

impl Rule {
    /// Whether the task has any of the listed values.
    fn any(&self, snapshot: &Snapshot, issue: &Issue) -> bool {
        let choices = self.choices();
        if self.column == Column::Priority {
            return choices
                .iter()
                .any(|v| number(self.column, v) == Some(issue.priority));
        }
        let text = self.column.text(snapshot, issue).to_lowercase();
        // A task can carry several labels or sprints.
        let parts: Vec<&str> = match self.column {
            Column::Labels | Column::Sprint => text.split([' ', ',']).collect(),
            _ => vec![&text],
        };
        choices
            .iter()
            .any(|v| parts.contains(&v.to_lowercase().as_str()))
    }
}

/// Keeps the rows that satisfy every rule and recounts the sections.
pub fn apply(snapshot: &Snapshot, rows: Vec<Row>, rules: &[Rule], now: i64) -> Vec<Row> {
    if rules.is_empty() {
        return rows;
    }
    let mut kept: Vec<Row> = Vec::new();
    let mut section = None;
    for row in rows {
        match row {
            Row::Section(title, _) => section = Some(title),
            Row::Issue(i) => {
                let issue = &snapshot.issues[i];
                if !rules.iter().all(|r| r.matches(snapshot, issue, now)) {
                    continue;
                }
                if let Some(title) = section.take() {
                    kept.push(Row::Section(title, 0));
                }
                kept.push(Row::Issue(i));
            }
        }
    }
    let mut count = 0;
    for row in kept.iter_mut().rev() {
        match row {
            Row::Issue(_) => count += 1,
            Row::Section(_, n) => *n = std::mem::take(&mut count),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        let issue = |id: &str, title: &str, priority, labels: &[&str]| Issue {
            id: id.into(),
            title: title.into(),
            status: "open".into(),
            priority,
            labels: labels.iter().map(|l| l.to_string()).collect(),
            ..Issue::default()
        };
        Snapshot::new(
            vec![
                issue("x-1", "Sync notes offline", 1, &["sprint-s01", "sync"]),
                issue("x-2", "Dark mode", 3, &["sprint-s02"]),
                issue("x-3", "Sync conflicts", 3, &[]),
            ],
            Vec::new(),
        )
    }

    fn passing(column: Column, operator: Operator, value: &str) -> Vec<String> {
        let s = snapshot();
        let rule = Rule::new(column, operator, value);
        s.issues
            .iter()
            .filter(|i| rule.matches(&s, i, 0))
            .map(|i| i.id.clone())
            .collect()
    }

    #[test]
    fn text_operators_ignore_case() {
        use Operator::*;
        assert_eq!(passing(Column::Title, Contains, "SYNC"), ["x-1", "x-3"]);
        assert_eq!(passing(Column::Title, Is, "dark mode"), ["x-2"]);
        assert_eq!(passing(Column::Title, Regex, "^sync (notes|x)"), ["x-1"]);
        assert_eq!(passing(Column::Labels, Is, "sync"), ["x-1"]);
    }

    #[test]
    fn numbers_compare_as_numbers() {
        use Operator::*;
        assert_eq!(passing(Column::Priority, Is, "P3"), ["x-2", "x-3"]);
        assert_eq!(passing(Column::Priority, Less, "2"), ["x-1"]);
        assert_eq!(passing(Column::Priority, AtLeast, "3"), ["x-2", "x-3"]);
        assert_eq!(number(Column::Time, "2h"), Some(120));
        assert_eq!(number(Column::Time, "3d"), Some(4320));
    }

    #[test]
    fn several_values_match_any_of_them() {
        use Operator::*;
        assert_eq!(passing(Column::Priority, Is, "1, 3"), ["x-1", "x-2", "x-3"]);
        assert_eq!(passing(Column::Priority, IsNot, "3"), ["x-1"]);
        assert_eq!(passing(Column::Sprint, Is, "s01, s02"), ["x-1", "x-2"]);
        let mut rule = Rule::new(Column::Status, Is, "open");
        rule.toggle("closed");
        assert_eq!(rule.value, "open, closed");
        rule.toggle("open");
        assert_eq!(rule.value, "closed");
    }

    #[test]
    fn unfinished_filters_hide_nothing() {
        assert_eq!(passing(Column::Title, Operator::Contains, "").len(), 3);
        assert_eq!(passing(Column::Time, Operator::More, "soon").len(), 3);
    }

    #[test]
    fn bad_input_is_explained() {
        let problem = |c, o, v| Rule::new(c, o, v).problem();
        assert!(problem(Column::Title, Operator::Regex, "(").is_some());
        assert!(problem(Column::Priority, Operator::Is, "high").is_some());
        assert!(problem(Column::Title, Operator::Contains, " ").is_some());
        assert!(problem(Column::Priority, Operator::Is, "p1").is_none());
    }

    #[test]
    fn sections_are_recounted_and_empty_ones_dropped() {
        let s = snapshot();
        let rows = vec![
            Row::Section("A", 2),
            Row::Issue(0),
            Row::Issue(1),
            Row::Section("B", 1),
            Row::Issue(2),
        ];
        let rule = Rule::new(Column::Priority, Operator::Is, "1");
        let kept = apply(&s, rows, &[rule], 0);
        assert!(matches!(kept[..], [Row::Section("A", 1), Row::Issue(0)]));
    }
}
