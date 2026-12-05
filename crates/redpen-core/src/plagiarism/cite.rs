//! Citations for a web result, as plain text (docs/modules/09-plagiarism-check.md, Scope 8), in
//! APA 7, MLA 9 and Chicago 18.
//!
//! A citation is built from the result's title, its site with a leading `www.` removed, its
//! address, the published date (only when the search gave one as `YYYY-MM-DD`) and the access
//! date (today, from the injected clock). Nothing is fetched: the citation is only as good as
//! the search result, which is why the report says to check it against the page.

use super::CitationStyle;
use crate::provider::search::SearchResult;

/// A calendar date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// MLA abbreviates every month except May, June and July.
const MLA_MONTHS: [&str; 12] = [
    "Jan.", "Feb.", "Mar.", "Apr.", "May", "June", "July", "Aug.", "Sept.", "Oct.", "Nov.", "Dec.",
];

const DAYS_IN_MONTH: [u32; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

impl Date {
    /// `YYYY-MM-DD` exactly (ten characters, a real month and a day that month can have);
    /// anything else, such as "3 days ago" or a date with a time, is no date.
    pub fn parse(text: &str) -> Option<Date> {
        let b = text.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let digits = |range: std::ops::Range<usize>| -> Option<u32> {
            let part = &text[range];
            part.bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| part.parse().ok())
                .flatten()
        };
        let (year, month, day) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
        if !(1..=12).contains(&month) || day == 0 || day > DAYS_IN_MONTH[month as usize - 1] {
            return None;
        }
        let year = i32::try_from(year).ok()?;
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        if month == 2 && day == 29 && !leap {
            return None;
        }
        Some(Date { year, month, day })
    }

    fn month_name(self) -> &'static str {
        MONTHS[(self.month as usize).clamp(1, 12) - 1]
    }

    /// `September 30, 2026`.
    pub fn long(self) -> String {
        format!("{} {}, {}", self.month_name(), self.day, self.year)
    }

    /// `2026, September 30`.
    pub fn apa(self) -> String {
        format!("{}, {} {}", self.year, self.month_name(), self.day)
    }

    /// `30 Sept. 2026`.
    pub fn mla(self) -> String {
        let month = MLA_MONTHS[(self.month as usize).clamp(1, 12) - 1];
        format!("{} {month} {}", self.day, self.year)
    }
}

/// The result's site as a citation names it: without a leading `www.`.
pub fn cited_site(site: &str) -> &str {
    let site = site.trim();
    site.strip_prefix("www.").unwrap_or(site)
}

/// The title followed by a full stop, unless it already ends in `?` or `!`.
fn closed(title: &str) -> String {
    if title.ends_with(['?', '!']) {
        title.to_string()
    } else {
        format!("{title}.")
    }
}

/// The citation of `r` in `style`, accessed on `accessed`.
pub fn cite(r: &SearchResult, style: CitationStyle, accessed: Date) -> String {
    let title = closed(r.title.trim());
    let site = cited_site(&r.site);
    let url = r.url.trim();
    let published = r.age.as_deref().and_then(Date::parse);
    match (style, published) {
        (CitationStyle::Apa7, Some(d)) => format!("{title} ({}). {site}. {url}", d.apa()),
        // APA gives a retrieval date only for a page designed to change over time and not
        // archived; a missing date alone does not call for one.
        (CitationStyle::Apa7, None) => format!("{title} (n.d.). {site}. {url}"),
        (CitationStyle::Mla9, published) => {
            let address = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))
                .unwrap_or(url);
            let date = published
                .map(|d| format!("{}, ", d.mla()))
                .unwrap_or_default();
            format!(
                "\"{title}\" {site}, {date}{address}. Accessed {}.",
                accessed.mla()
            )
        }
        // The title comes first: a site known only by its address names no owner or sponsor to
        // list the entry under, so the address stands for the site's name, as in APA and MLA.
        (CitationStyle::Chicago18, Some(d)) => {
            format!("\"{title}\" {site}. {}. {url}.", d.long())
        }
        (CitationStyle::Chicago18, None) => {
            format!("\"{title}\" {site}. Accessed {}. {url}.", accessed.long())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reefs(age: Option<&str>) -> SearchResult {
        SearchResult {
            url: "https://www.example.org/reefs/coral".into(),
            title: "Coral reefs of the world".into(),
            snippet: String::new(),
            site: "www.example.org".into(),
            age: age.map(str::to_string),
        }
    }

    const ACCESSED: Date = Date {
        year: 2026,
        month: 10,
        day: 26,
    };

    #[test]
    fn the_six_strings_of_the_specification() {
        let dated = reefs(Some("2026-09-30"));
        let undated = reefs(None);
        assert_eq!(
            cite(&dated, CitationStyle::Apa7, ACCESSED),
            "Coral reefs of the world. (2026, September 30). example.org. https://www.example.org/reefs/coral"
        );
        assert_eq!(
            cite(&undated, CitationStyle::Apa7, ACCESSED),
            "Coral reefs of the world. (n.d.). example.org. https://www.example.org/reefs/coral"
        );
        assert_eq!(
            cite(&dated, CitationStyle::Mla9, ACCESSED),
            "\"Coral reefs of the world.\" example.org, 30 Sept. 2026, www.example.org/reefs/coral. Accessed 26 Oct. 2026."
        );
        assert_eq!(
            cite(&undated, CitationStyle::Mla9, ACCESSED),
            "\"Coral reefs of the world.\" example.org, www.example.org/reefs/coral. Accessed 26 Oct. 2026."
        );
        assert_eq!(
            cite(&dated, CitationStyle::Chicago18, ACCESSED),
            "\"Coral reefs of the world.\" example.org. September 30, 2026. https://www.example.org/reefs/coral."
        );
        assert_eq!(
            cite(&undated, CitationStyle::Chicago18, ACCESSED),
            "\"Coral reefs of the world.\" example.org. Accessed October 26, 2026. https://www.example.org/reefs/coral."
        );
    }

    #[test]
    fn a_title_ending_in_a_question_or_exclamation_mark_gets_no_full_stop() {
        let mut r = reefs(Some("2026-09-30"));
        r.title = "Are reefs dying?".into();
        assert_eq!(
            cite(&r, CitationStyle::Apa7, ACCESSED),
            "Are reefs dying? (2026, September 30). example.org. https://www.example.org/reefs/coral"
        );
        assert_eq!(
            cite(&r, CitationStyle::Mla9, ACCESSED),
            "\"Are reefs dying?\" example.org, 30 Sept. 2026, www.example.org/reefs/coral. Accessed 26 Oct. 2026."
        );
        assert_eq!(
            cite(&r, CitationStyle::Chicago18, ACCESSED),
            "\"Are reefs dying?\" example.org. September 30, 2026. https://www.example.org/reefs/coral."
        );
        r.title = "Save the reefs!".into();
        assert!(cite(&r, CitationStyle::Apa7, ACCESSED).starts_with("Save the reefs! (2026"));
    }

    #[test]
    fn mla_abbreviates_every_month_but_may_june_and_july() {
        let names: Vec<String> = (1..=12)
            .map(|month| {
                Date {
                    year: 2026,
                    month,
                    day: 5,
                }
                .mla()
            })
            .collect();
        assert_eq!(
            names,
            [
                "5 Jan. 2026",
                "5 Feb. 2026",
                "5 Mar. 2026",
                "5 Apr. 2026",
                "5 May 2026",
                "5 June 2026",
                "5 July 2026",
                "5 Aug. 2026",
                "5 Sept. 2026",
                "5 Oct. 2026",
                "5 Nov. 2026",
                "5 Dec. 2026"
            ]
        );
        let march = Date {
            year: 2027,
            month: 3,
            day: 9,
        };
        let undated = reefs(None);
        assert!(cite(&undated, CitationStyle::Mla9, march).ends_with("Accessed 9 Mar. 2027."));
        assert!(!cite(&undated, CitationStyle::Apa7, march).contains("March"));
        assert!(
            cite(&undated, CitationStyle::Chicago18, march).contains("Accessed March 9, 2027.")
        );
    }

    #[test]
    fn only_an_iso_date_is_a_published_date() {
        assert_eq!(
            Date::parse("2026-10-26"),
            Some(Date {
                year: 2026,
                month: 10,
                day: 26
            })
        );
        assert_eq!(Date::parse("2024-02-29").map(|d| d.day), Some(29));
        for not_a_date in [
            "",
            "3 days ago",
            "2026-9-30",
            "2026-13-01",
            "2026-02-30",
            "2026-02-29",
            "2026-00-10",
            "2026-09-00",
            "2026-09-30T10:00:00",
            "September 30, 2026",
            "２０２６-09-30",
        ] {
            assert_eq!(Date::parse(not_a_date), None, "{not_a_date}");
        }
        // A result whose age is not a date is cited without one.
        let vague = reefs(Some("3 days ago"));
        assert_eq!(
            cite(&vague, CitationStyle::Apa7, ACCESSED),
            cite(&reefs(None), CitationStyle::Apa7, ACCESSED)
        );
    }

    #[test]
    fn the_site_loses_only_a_leading_www_and_mla_only_the_scheme() {
        assert_eq!(cited_site("www.example.org"), "example.org");
        assert_eq!(cited_site("en.example.org"), "en.example.org");
        assert_eq!(cited_site("wwwexample.org"), "wwwexample.org");
        let mut r = reefs(None);
        r.url = "http://example.org/a".into();
        r.site = "example.org".into();
        assert_eq!(
            cite(&r, CitationStyle::Mla9, ACCESSED),
            "\"Coral reefs of the world.\" example.org, example.org/a. Accessed 26 Oct. 2026."
        );
    }
}
