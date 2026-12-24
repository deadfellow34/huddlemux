//! The plan of a turn as one text for the window.
use super::{
    ask::{PLAN, prose},
    detail::head,
};

/// Stands below a plan that is cut short. Nothing is granted with a plan, so its
/// start is worth more to the user than a refusal.
const CUT: &str =
    "\n\nPlanın devamı çok uzun olduğu için gösterilemiyor. Daha kısa yazmasını iste.";

/// None when the plan says nothing that could be seen.
pub(crate) fn proposal(plan: &str) -> Option<String> {
    let text = prose(plan);
    if text.len() <= PLAN {
        return (!text.is_empty()).then_some(text);
    }
    Some(head(&text, PLAN - CUT.len()).to_owned() + CUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_keeps_its_markdown_and_loses_what_nobody_sees() {
        let plan = "# Plan\r\n\r\n1. Bir\u{202e}\n\t- iki\n\n";
        assert_eq!(
            proposal(plan).as_deref(),
            Some("# Plan\n\n1. Bir\n    - iki")
        );
        for nothing in ["", " \n", "\u{200b}\u{200d}\n"] {
            assert_eq!(proposal(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn a_long_plan_is_cut_and_says_so() {
        let whole = "ş".repeat(PLAN / 2);
        assert_eq!(proposal(&whole).as_deref(), Some(whole.as_str()));
        let cut = proposal(&(whole + "ş")).unwrap();
        assert!(cut.len() <= PLAN && cut.len() > PLAN - 8, "{}", cut.len());
        assert!(cut.starts_with("şş") && cut.ends_with(CUT));
    }
}
