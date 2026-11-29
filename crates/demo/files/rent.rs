//! The rent for each month of the lease, with the late fee from section 2.

/// Euros per month.
const RENT: u32 = 1_450;
/// A payment more than this many days late costs [`LATE_FEE`].
const GRACE_DAYS: u32 = 10;
const LATE_FEE: u32 = 20;

/// What a tenant owes for one month, paid `days_late` days after the first.
pub fn due(days_late: u32) -> u32 {
    if days_late > GRACE_DAYS {
        RENT + LATE_FEE
    } else {
        RENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fee_starts_after_ten_days() {
        assert_eq!(due(0), 1_450);
        assert_eq!(due(10), 1_450);
        assert_eq!(due(11), 1_470);
    }
}
