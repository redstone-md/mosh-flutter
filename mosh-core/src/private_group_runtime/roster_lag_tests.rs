use super::{lag_claim, LagClaim};
use crate::private_group_runtime::ROSTER_LAG_HORIZON;

mod lag_claim {
    use super::*;

    #[test]
    fn a_claim_of_the_roster_we_hold() {
        assert_eq!(lag_claim(Some(7), Some(7)), LagClaim::NotNewer);
    }

    #[test]
    fn a_claim_of_an_older_roster() {
        assert_eq!(lag_claim(Some(7), Some(6)), LagClaim::NotNewer);
    }

    #[test]
    fn a_commit_that_claims_no_roster() {
        assert_eq!(lag_claim(Some(7), None), LagClaim::NotNewer);
    }

    #[test]
    fn neither_side_has_a_roster() {
        assert_eq!(lag_claim(None, None), LagClaim::NotNewer);
    }

    #[test]
    fn a_claim_one_roster_ahead() {
        assert_eq!(lag_claim(Some(7), Some(8)), LagClaim::Buffer(8));
    }

    #[test]
    fn a_claim_while_we_hold_no_roster() {
        assert_eq!(lag_claim(None, Some(3)), LagClaim::Buffer(3));
    }

    #[test]
    fn a_claim_exactly_at_the_horizon() {
        assert_eq!(
            lag_claim(Some(7), Some(7 + ROSTER_LAG_HORIZON)),
            LagClaim::Buffer(7 + ROSTER_LAG_HORIZON)
        );
    }

    #[test]
    fn a_claim_one_past_the_horizon() {
        assert_eq!(
            lag_claim(Some(7), Some(8 + ROSTER_LAG_HORIZON)),
            LagClaim::BeyondHorizon(8 + ROSTER_LAG_HORIZON)
        );
    }

    #[test]
    fn a_claim_of_the_ceiling_while_the_horizon_overflows() {
        assert_eq!(
            lag_claim(Some(u64::MAX - ROSTER_LAG_HORIZON / 2), Some(u64::MAX)),
            LagClaim::BeyondHorizon(u64::MAX)
        );
    }
}
