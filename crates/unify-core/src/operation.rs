use crate::Installation;
use serde::{Deserialize, Serialize};

pub const PLAN_SCHEMA_VERSION: u16 = 1;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationAction {
    Install,
    Update,
    Remove,
    Repair,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanConfidence {
    Estimated,
    ProviderReported,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlannedEffect {
    pub kind: String,
    pub description: String,
    pub reversible: bool,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanPrecondition {
    pub kind: String,
    pub description: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperationPlan {
    pub schema_version: u16,
    pub id: String,
    pub action: OperationAction,
    pub target: Installation,
    pub created_at: u64,
    pub expires_at: u64,
    pub from_version: Option<String>,
    pub to_version: Option<String>,
    pub effects: Vec<PlannedEffect>,
    pub preconditions: Vec<PlanPrecondition>,
    pub confidence: PlanConfidence,
    pub state_fingerprint: String,
    pub effects_fingerprint: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanConfirmation {
    pub plan_id: String,
    pub effects_fingerprint: String,
    pub confirmed_at: u64,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum PlanError {
    AmbiguousTarget,
    MissingTarget,
    UnsafeTarget,
    Expired,
    TargetChanged,
    EffectsChanged,
    WrongPlan,
}

fn stable_hash<T: Serialize + ?Sized>(value: &T) -> String {
    let encoded = serde_json::to_string(value).expect("plan fingerprints use serializable values");
    let mut hash = 0xcbf29ce484222325u64;
    for byte in encoded.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn fingerprint_installation(target: &Installation) -> String {
    stable_hash(target)
}
pub fn fingerprint_effects(effects: &[PlannedEffect]) -> String {
    stable_hash(effects)
}

pub fn select_exact_target(candidates: &[Installation]) -> Result<Installation, PlanError> {
    match candidates {
        [] => Err(PlanError::MissingTarget),
        [target] => {
            validate_target(target)?;
            Ok(target.clone())
        }
        _ => Err(PlanError::AmbiguousTarget),
    }
}

pub fn validate_target(target: &Installation) -> Result<(), PlanError> {
    let fields = [&target.native_id, &target.locator];
    if fields.iter().any(|value| {
        value.is_empty()
            || value
                .chars()
                .any(|c| matches!(c, '\0' | '\n' | '\r' | '*' | '[' | ']'))
    }) {
        return Err(PlanError::UnsafeTarget);
    }
    Ok(())
}

pub struct PlanInput {
    pub action: OperationAction,
    pub target: Installation,
    pub created_at: u64,
    pub valid_for_secs: u64,
    pub to_version: Option<String>,
    pub effects: Vec<PlannedEffect>,
    pub preconditions: Vec<PlanPrecondition>,
    pub confidence: PlanConfidence,
}

pub fn build_plan(input: PlanInput) -> Result<OperationPlan, PlanError> {
    let PlanInput {
        action,
        target,
        created_at,
        valid_for_secs,
        to_version,
        effects,
        preconditions,
        confidence,
    } = input;
    validate_target(&target)?;
    let state_fingerprint = fingerprint_installation(&target);
    let effects_fingerprint = fingerprint_effects(&effects);
    let seed = serde_json::json!({
        "action": action,
        "target_key": target.key(),
        "state": state_fingerprint,
        "effects": effects_fingerprint,
    });
    let id = format!("plan-{}", stable_hash(&seed));
    Ok(OperationPlan {
        schema_version: PLAN_SCHEMA_VERSION,
        id,
        action,
        from_version: target.revision.clone().or(target.version.clone()),
        to_version,
        target,
        created_at,
        expires_at: created_at.saturating_add(valid_for_secs),
        effects,
        preconditions,
        confidence,
        state_fingerprint,
        effects_fingerprint,
    })
}

pub fn validate_plan(
    plan: &OperationPlan,
    current: &Installation,
    now: u64,
) -> Result<(), PlanError> {
    if now >= plan.expires_at {
        return Err(PlanError::Expired);
    }
    if plan.target.key() != current.key()
        || plan.state_fingerprint != fingerprint_installation(current)
    {
        return Err(PlanError::TargetChanged);
    }
    Ok(())
}

pub fn validate_confirmation(
    plan: &OperationPlan,
    confirmation: &PlanConfirmation,
) -> Result<(), PlanError> {
    if confirmation.plan_id != plan.id {
        return Err(PlanError::WrongPlan);
    }
    if confirmation.effects_fingerprint != plan.effects_fingerprint {
        return Err(PlanError::EffectsChanged);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProviderId, Scope};

    fn target() -> Installation {
        let mut target = Installation::new(ProviderId::Pacman, Scope::System, "bash", "bash");
        target.version = Some("1.0".into());
        target.architecture = Some("x86_64".into());
        target.origin = Some("core".into());
        target
    }

    fn effects() -> Vec<PlannedEffect> {
        vec![PlannedEffect {
            kind: "package".into(),
            description: "atualizar bash".into(),
            reversible: false,
        }]
    }

    #[test]
    fn exact_target_is_required_and_structured() {
        assert_eq!(select_exact_target(&[]), Err(PlanError::MissingTarget));
        let one = target();
        assert_eq!(
            select_exact_target(std::slice::from_ref(&one)).unwrap(),
            one
        );
        assert_eq!(
            select_exact_target(&[one.clone(), one]),
            Err(PlanError::AmbiguousTarget)
        );
        let mut bad = target();
        bad.native_id = "bash*".into();
        assert_eq!(select_exact_target(&[bad]), Err(PlanError::UnsafeTarget));
    }

    #[test]
    fn expiration_state_change_and_effect_change_force_replanning() {
        let current = target();
        let mut plan = build_plan(PlanInput {
            action: OperationAction::Update,
            target: current.clone(),
            created_at: 100,
            valid_for_secs: 60,
            to_version: Some("1.1".into()),
            effects: effects(),
            preconditions: vec![],
            confidence: PlanConfidence::Estimated,
        })
        .unwrap();
        assert_eq!(validate_plan(&plan, &current, 159), Ok(()));
        assert_eq!(validate_plan(&plan, &current, 160), Err(PlanError::Expired));
        let mut changed = current.clone();
        changed.version = Some("1.0.1".into());
        assert_eq!(
            validate_plan(&plan, &changed, 101),
            Err(PlanError::TargetChanged)
        );
        let confirmation = PlanConfirmation {
            plan_id: plan.id.clone(),
            effects_fingerprint: plan.effects_fingerprint.clone(),
            confirmed_at: 110,
        };
        assert_eq!(validate_confirmation(&plan, &confirmation), Ok(()));
        plan.effects.push(PlannedEffect {
            kind: "dependency".into(),
            description: "dependência estimada".into(),
            reversible: false,
        });
        plan.effects_fingerprint = fingerprint_effects(&plan.effects);
        assert_eq!(
            validate_confirmation(&plan, &confirmation),
            Err(PlanError::EffectsChanged)
        );
    }

    #[test]
    fn plans_distinguish_estimates_from_provider_reporting() {
        let input = |confidence| PlanInput {
            action: OperationAction::Install,
            target: target(),
            created_at: 1,
            valid_for_secs: 10,
            to_version: None,
            effects: effects(),
            preconditions: vec![],
            confidence,
        };
        let estimated = build_plan(input(PlanConfidence::Estimated)).unwrap();
        let reported = build_plan(input(PlanConfidence::ProviderReported)).unwrap();
        assert_eq!(estimated.confidence, PlanConfidence::Estimated);
        assert_eq!(reported.confidence, PlanConfidence::ProviderReported);
    }
}
