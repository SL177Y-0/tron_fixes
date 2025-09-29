use crate::*;
use bridge_common::assets::{AssetId, AssetType};
use bridge_common::{ForeignTokenStatus, InwardRemittance, Network};
use frame_support::dispatch;
use frame_support::traits::fungibles::Mutate;
use frame_support::traits::tokens::{Fortitude, Precision, Preservation};
use frame_support::traits::{Currency, ExistenceRequirement, WithdrawReasons};
use primitive_types::H160;
use sp_runtime::SaturatedConversion;

impl<T: Config> Pallet<T>
where
    <T as frame_system::Config>::AccountId: From<H160>,
    <T as pallet_assets::Config>::AssetId: From<u128>,
    <T as pallet_assets::Config>::Balance: From<<<T as pallet::Config>::Currency as Currency<<T as frame_system::Config>::AccountId>>::Balance>
{

    pub fn deposit_asset(
        inward_remittance: &InwardRemittance,
        network: Network
    )  -> dispatch::DispatchResult {

        if inward_remittance.token_address.is_zero() {
            // Its native asset
            let _ = <T as pallet::Config>::Currency::deposit_creating(
                &inward_remittance.beneficiary.into(),
                inward_remittance.amount.saturated_into(),
            );
        } else {
            let asset_type = AssetType::new(network, inward_remittance.token_address);
            // Check token status before processing deposit
            if let Some(status) = <ForeignTokenStatusMap<T>>::get(&asset_type) {
                // Only allow deposits if token is Active or WithdrawalsDisabled
                match status {
                    ForeignTokenStatus::DepositsDisabled | ForeignTokenStatus::Frozen => {
                        return Err(Error::<T>::TokenDepositsDisabled.into());
                    },
                    _ => {}
                }
            } else {
                // Token not registered, can't deposit
                return Err(Error::<T>::TokenNotRegistered.into());
            }
            let identifier = asset_type.to_identifier();
            let beneificary: <T as frame_system::Config>::AccountId = inward_remittance.beneficiary.into();
            let id = <T as pallet_assets::Config>::AssetIdParameter::from(identifier.into());
            pallet_assets::Pallet::<T>::mint_into(id.into(), &beneificary, inward_remittance.amount.saturated_into())?;
        }

        Ok(())
    }

    pub fn withdraw_asset(
        beneficiary: &T::AccountId,
        amount: <<T as Config>::Currency as Currency<T::AccountId>>::Balance,
        asset_id: bridge_common::assets::AssetId)  -> dispatch::DispatchResult {

        // Debit the full amount
        match asset_id {
            AssetId::Native => {
                let _ = <T as pallet::Config>::Currency::withdraw(
                    &beneficiary,
                    amount,
                    WithdrawReasons::TRANSFER,
                    ExistenceRequirement::KeepAlive,
                )?;
            }
            AssetId::Foreign(asset_type) => {
                // Check token status before processing withdrawal
                if let Some(status) = <ForeignTokenStatusMap<T>>::get(&asset_type) {
                    // Only allow withdrawals if token is Active or DepositsDisabled
                    match status {
                        ForeignTokenStatus::WithdrawalsDisabled | ForeignTokenStatus::Frozen => {
                            return Err(Error::<T>::TokenWithdrawalsDisabled.into());
                        },
                        _ => {}
                    }
                } else {
                    // Token not registered, can't withdraw
                    return Err(Error::<T>::TokenNotRegistered.into());
                }
                let identifier = asset_type.to_identifier();
                let id = <T as pallet_assets::Config>::AssetIdParameter::from(identifier.into());
                pallet_assets::Pallet::<T>::burn_from(id.into(), beneficiary, amount.into(), Preservation::Preserve, Precision::Exact, Fortitude::Polite)?;
            }
        }

        Ok(())
    }

}
