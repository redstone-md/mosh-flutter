//! DM offers in a channel. The invitation names the offerer's account, so
//! the offer is sealed to the one member it is for (see [`super::pseudonym`]):
//! the rest of the channel sees only that someone offered that member a DM.
use super::*;
use crate::message_deletion::MessageOrigin;
use base64::{engine::general_purpose::STANDARD, Engine};

/// What a sealed offer opens to.
#[derive(Serialize, Deserialize)]
pub(super) struct SignedOffer {
    pub(super) offer: DmOffer,
    pub(super) origin: MessageOrigin,
}

impl ChannelSession {
    pub(super) fn publish_dm_offer(
        &self,
        target_fingerprint: String,
        invite_uri: String,
    ) -> Result<(), ChannelRuntimeError> {
        let offer = DmOffers::mint(
            self.display_name.clone(),
            self.device_fingerprint.clone(),
            target_fingerprint.clone(),
            invite_uri,
        );
        let origin = MessageOrigin::sign(
            &self.offer_context(),
            &offer.offer_id,
            &offer.signing_bytes().map_err(ChannelRuntimeError::Codec)?,
            &self.identity,
            None,
        )
        .map_err(ChannelRuntimeError::Codec)?;
        let plaintext = serde_json::to_vec(&SignedOffer { offer, origin })
            .map_err(|error| ChannelRuntimeError::Codec(error.to_string()))?;
        let sealed = pseudonym::seal_to(&target_fingerprint, &plaintext)
            .map_err(ChannelRuntimeError::Codec)?;
        publish_json(
            &self.node,
            &self.mesh_id,
            &self.blob_topic,
            &ChannelBlobEnvelope::DmOffer {
                target_fingerprint,
                sealed: STANDARD.encode(sealed),
            },
        )
    }

    /// Keeps an offer sealed to this member once its channel key signed
    /// it and the invitation it carries is owned and aimed here.
    pub(super) fn receive_dm_offer(&mut self, sealed: &str) -> Result<(), ChannelRuntimeError> {
        let codec = |error: String| ChannelRuntimeError::Codec(error);
        let sealed = STANDARD
            .decode(sealed)
            .map_err(|error| codec(error.to_string()))?;
        let opened = pseudonym::open(&self.identity, &sealed).map_err(codec)?;
        let SignedOffer { mut offer, origin } =
            serde_json::from_slice(&opened).map_err(|error| codec(error.to_string()))?;
        self.verify_offer(&offer, &origin).map_err(codec)?;
        offer.authenticated = Some(true);
        self.dm_offers.receive(offer, &self.device_fingerprint);
        Ok(())
    }

    fn offer_context(&self) -> String {
        format!("channel-offer:{}", self.name)
    }

    fn verify_offer(&self, offer: &DmOffer, origin: &MessageOrigin) -> Result<(), String> {
        origin.verify(
            &self.offer_context(),
            &offer.offer_id,
            &offer.signing_bytes()?,
        )?;
        if origin.author != offer.from_fingerprint {
            return Err("channel offer author mismatch".into());
        }
        crate::private_dm_runtime::invite_ownership::offered_invite_owner(
            &offer.invite_uri,
            &offer.target_fingerprint,
        )
        .map(drop)
    }
}
