use crate::constants::{AUCTION_DURATION, BLOCKS_PER_DAY, RENEWAL_GRACE_PERIOD};
use crate::types::{BalanceOf, PricingModel};
use crate::{Config, Pallet};
use frame_system::pallet_prelude::BlockNumberFor;
use sp_runtime::SaturatedConversion;
use sp_runtime::Saturating;

impl<T: Config> Pallet<T> {
	/// Calculate the total price (in balance units) that needs to be paid given
	/// a pricing model, domain name length, desired number of years, and
	/// (optionally) the expiry block of an existing registration.
	///
	/// The logic follows the high-level rules outlined in the project
	/// documentation:
	///   1. For `PricingModel::Fixed` the price is a flat fee.
	///   2. For `PricingModel::Dynamic` the base fee depends on the label
	///      length (3, 4 or 5+ characters) and is multiplied by the number of
	///      years requested.
	///   3. If the registration has fully expired (expiry + grace) but is
	///      still within the premium Dutch-auction window (21 days), an
	///      additional premium is added that decays exponentially from
	///      `start_premium` down to 0 over the auction duration.
	pub fn calculate_total_price(
		pricing: &PricingModel,
		label_len: usize,
		years: u32,
		now: BlockNumberFor<T>,
		existing_expiry: Option<BlockNumberFor<T>>,
	) -> BalanceOf<T> {
		let mut cost_u128: u128 = match pricing {
			PricingModel::Fixed { fee } => *fee,
			PricingModel::Dynamic {
				base_3,
				base_4,
				base_5_plus,
				..
			} => {
				let base = if label_len == 3 {
					*base_3
				} else if label_len == 4 {
					*base_4
				} else {
					*base_5_plus
				};
				base.saturating_mul(years as u128)
			}
		};

		// --- Premium Dutch-auction logic (Dynamic pricing only) ---
		if let PricingModel::Dynamic { start_premium, .. } = pricing {
			if let Some(expiry) = existing_expiry {
				let grace_end: BlockNumberFor<T> =
					expiry.saturating_add(RENEWAL_GRACE_PERIOD.into());
				let auction_end: BlockNumberFor<T> =
					grace_end.saturating_add(AUCTION_DURATION.into());

				// Only apply premium if we are within the auction window.
				if now > grace_end && now <= auction_end {
					// -----------------------------------------------------------------
					// Exponential decay implementation (halving each day)
					// Inspired by ENS ExponentialPremiumPriceOracle:
					//   premium = (start_premium >> days_elapsed) - floor_value
					// where `days_elapsed` is the number of full days since the
					// start of the auction window and `floor_value` is the value
					// reached after AUCTION_DURATION (21 days), ensuring the curve
					// hits zero exactly at the end of the auction period.
					// -----------------------------------------------------------------
					let elapsed_blocks: u128 = (now - grace_end).saturated_into::<u128>();
					let blocks_per_day: u128 = BLOCKS_PER_DAY as u128;
					let days_elapsed: u32 = (elapsed_blocks / blocks_per_day)
						.saturated_into::<u32>()
						.min(127); // protect against overshifts

					// Base exponential decay: halve each day.
					let mut premium = start_premium >> days_elapsed;

					// Compute the floor value (value at AUCTION_DURATION) once per call.
					let floor_shift: u32 = (AUCTION_DURATION / BLOCKS_PER_DAY) as u32;
					let floor_value = start_premium >> floor_shift;

					// Shift curve down so that it reaches 0 exactly at the end.
					premium = premium.saturating_sub(floor_value);

					cost_u128 = cost_u128.saturating_add(premium);
				}
			}
		}

		cost_u128.saturated_into::<BalanceOf<T>>()
	}
}
