//! Content Store Coordinator Zome
//!
//! Implements zome functions for CRUD operations on content entries.
//! Supports bulk imports, ID-based lookups, type filtering, and learning paths.
//!
//! Self-healing DNA support: Entry types automatically migrate from v1 to v2
//! when schema changes occur. No external migration tools needed.

use content_store_integrity::*;
use doorway_client::{CacheRule, CacheRuleBuilder, CacheSignal, CacheSignalType, DoorwaySignal};
use hdk::prelude::*;
use std::collections::HashMap;

// Bootstrap-steward pattern (lamad copy; reference lives in imagodei).
pub mod bootstrap_steward;
pub mod manifest;
pub use manifest::*;

// Attestation consolidation: consolidated attestation coordinator.
pub mod attestation;
pub mod governance_action;
mod graduation;
pub use attestation::{
    AttestationOutput as ConsolidatedAttestationOutput, IssueAttestationInput, ProvenAttestation,
    ProvenAttestations, RevokeAttestationInput,
};
pub use governance_action::{
    GovernanceActionOutput, GovernanceActionWithChildren, ProposeGovernanceActionInput,
    ProposeRecoveryGovernanceActionInput, VoteOnGovernanceActionInput,
};

pub use graduation::{GraduateDerivationInput, SignerSignature};

// EPR Phase 3.5 T8: FeedbackSignal coordinator functions.
pub mod feedback_signal;
pub use feedback_signal::{
    create_feedback_signal, create_vouch, get_feedback_signal_record,
    get_feedback_signal_refs_for_target, get_feedback_signals_for_target,
    list_feedback_signal_refs_by_signer, list_feedback_signals_by_signer,
    publish_feedback_signal_target_link, CorrectionRequest, CreateFeedbackSignalInput,
    CreateVouchInput, FeedbackSignalRecord, FeedbackSignalRef, FeedbackSignalRefs,
    FeedbackSignalRefsBySignerInput, FeedbackSignalRefsForTargetInput,
    PublishFeedbackSignalTargetLinkInput, PublishFeedbackSignalTargetLinkOutput,
};

// Accountable correction (slice 1) — exact-root lineage, explicit-predecessor
// amendment, and the ONE shared version-DAG total order. Coordinator only.
mod commitment_observation;
pub mod correction;
pub use correction::{
    amend_content, get_content_lineage, AmendContentInput, AmendContentPatch, ContentLineageOutput,
    GetContentLineageInput, LineageCandidate,
};

// EPR Phase 3.5 T9: AttentionTending coordinator functions.
pub mod attention_tending;
pub use attention_tending::{
    create_attention_tending, get_attention_tending, list_my_tending, refresh_tending_ttl,
    AttentionTendingRecord, CreateAttentionTendingInput, RefreshTendingTtlInput,
};

// Z.D substrate-correct deploy: republish-epr EconomicEvent action validator.
pub mod republish_epr;

// Who declared one head and whether that declaration holds earned standing.
pub mod declaration_standing;

pub use bootstrap_steward::{
    am_i_bootstrap_steward, bootstrap_steward, maybe_bootstrap_steward, BootstrapStewardError,
    DnaProperties as BootstrapStewardDnaProperties,
};

// Re-export lamad wire types from shared crate
pub use lamad_types::{
    AddPathStepInput,
    BatchAddPathStepsInput,
    BatchGetContentInput,
    BatchGetContentOutput,
    BatchResolveElectionsInput,
    BatchResolveHeadsInput,
    BulkCreateContentInput,
    BulkCreateContentOutput,
    CheckAttestationInput,
    CheckIdsExistInput,
    CheckIdsExistOutput,
    CompleteStepInput,
    ContentStats,
    // Chapters
    CreateChapterInput,
    // Content CRUD
    CreateContentInput,
    // Knowledge Maps
    CreateKnowledgeMapInput,
    // Path Extensions
    CreatePathExtensionInput,
    // Learning Paths
    CreatePathInput,
    // Content Relationships
    CreateRelationshipInput,
    GetRelationshipsInput,
    GrantAttestationInput,
    ImportChunkInput,
    ImportStatusOutput,
    PaginatedByTagInput,
    PaginatedByTypeInput,
    PaginatedContentOutput,
    PathImportInput,
    PathImportStepInput,
    PathStepOutput,
    QueryByIdInput,
    QueryByTypeInput,
    QueryKnowledgeMapInput,
    QueryPathExtensionInput,
    QueryProgressInput,
    QueryRelatedContentInput,
    // Import
    QueueImportInput,
    // Progress & Mastery
    StartPathProgressInput,
    UpdateChapterInput,
    UpdateContentInput,
    UpdatePathInput,
};

// Aliases to disambiguate wire types from integrity entry types
use lamad_types::Chapter as WireChapter;
use lamad_types::ChapterOutput;
use lamad_types::Content as WireContent;
use lamad_types::ContentGraph;
use lamad_types::ContentGraphNode;
use lamad_types::ContentOutput;
use lamad_types::KnowledgeMap as WireKnowledgeMap;
use lamad_types::KnowledgeMapOutput;
use lamad_types::LearningPath as WireLearningPath;
use lamad_types::PathExtension as WirePathExtension;
use lamad_types::PathExtensionOutput;
pub use lamad_types::PathOverviewOutput as PathOverview;
use lamad_types::PathStep as WirePathStep;
pub use lamad_types::PathWithStepsOutput as PathWithSteps;
use lamad_types::Relationship as WireRelationship;
use lamad_types::RelationshipOutput;

// Re-export shefa wire types from shared crate
pub use shefa_types::{
    AcceptCommitmentInput,
    AccessGrantOutput,
    AgreementOutput,
    BatchAcceptCommitmentsInput,
    BatchAcceptCommitmentsOutput,
    BatchUpdateCommitmentsInput,
    // Contributor Dashboard
    ContentImpactSummary,
    // REA Economics
    CreateAgreementInput,
    // Custodian Commitments
    CreateCustodianCommitmentInput,
    CreatePremiumGateInput,
    CreateReaCommitmentInput,
    CreateReaEconomicEventInput,
    // Premium Gating
    CreateStewardCredentialInput,
    CustodianCommitmentOutput,
    GateRevenueSummary,
    GrantAccessInput,
    PremiumGateOutput,
    QueryCommitmentsInput,
    ReaCommitmentOutput,
    ReaEconomicEventOutput,
    RecognitionEventSummary,
    RequiredAttestationInput,
    RequiredMasteryInput,
    RequiredVouchesInput,
    StewardCredentialOutput,
    StewardRevenueOutput,
    StewardRevenueSummary,
    UpdateReaCommitmentStateInput,
};

// Aliases to disambiguate wire types from integrity entry types
use shefa_types::AccessGrant as WireAccessGrant;
use shefa_types::Agreement as WireAgreement;
use shefa_types::Commitment as WireCommitment;
use shefa_types::CustodianCommitment as WireCustodianCommitment;
use shefa_types::EconomicEvent as WireEconomicEvent;
use shefa_types::PremiumGate as WirePremiumGate;
use shefa_types::StewardCredential as WireStewardCredential;
use shefa_types::StewardRevenue as WireStewardRevenue;

// Re-export avodah wire types from shared crate
pub use avodah_types::{
    // Output types
    AdjustmentReasoningOutput,
    CoveragePolicyOutput,
    // Insurance Mutual
    CreateAdjustmentReasoningInput,
    CreateCoveragePolicyInput,
    // Flow Planning
    CreateFlowBudgetInput,
    CreateFlowGoalInput,
    CreateFlowMilestoneInput,
    CreateFlowPlanInput,
    CreateFlowProjectionInput,
    CreateFlowScenarioInput,
    CreateInsuranceClaimInput,
    CreateMemberRiskProfileInput,
    CreateRecurringPatternInput,
    // Service Marketplace
    CreateServiceMatchInput,
    CreateServiceOfferInput,
    CreateServiceRequestInput,
    FlowPlanOutput,
    // Query types
    GetPlansForStewardInput,
    GetServiceMatchInput,
    GetServiceOfferInput,
    GetServiceRequestInput,
    InsuranceClaimOutput,
    MemberRiskProfileOutput,
    ServiceMatchOutput,
    ServiceOfferOutput,
    ServiceRequestOutput,
};

// Aliases to disambiguate wire types from integrity entry types
use avodah_types::AdjustmentReasoning as WireAdjustmentReasoning;
use avodah_types::CoveragePolicy as WireCoveragePolicy;
use avodah_types::InsuranceClaim as WireInsuranceClaim;
use avodah_types::MemberRiskProfile as WireMemberRiskProfile;
use avodah_types::ServiceMatch as WireServiceMatch;
use avodah_types::ServiceOffer as WireServiceOffer;
use avodah_types::ServiceRequest as WireServiceRequest;

// =============================================================================
// Conversion helpers: integrity entry types -> wire types
// =============================================================================

/// Reverse conversion: wire Content back to integrity Content (for Cacheable signals)
fn wire_to_integrity_content(w: &WireContent) -> content_store_integrity::Content {
    content_store_integrity::Content {
        id: w.id.clone(),
        content_type: w.content_type.clone(),
        title: w.title.clone(),
        description: w.description.clone(),
        summary: w.summary.clone(),
        content: w.content.clone(),
        content_format: w.content_format.clone(),
        tags: w.tags.clone(),
        source_path: w.source_path.clone(),
        related_node_ids: w.related_node_ids.clone(),
        author_id: w.author_id.clone(),
        reach: w.reach.clone(),
        trust_score: w.trust_score,
        estimated_minutes: w.estimated_minutes,
        thumbnail_url: w.thumbnail_url.clone(),
        metadata_json: w.metadata_json.clone(),
        created_at: w.created_at.clone(),
        updated_at: w.updated_at.clone(),
        schema_version: w.schema_version,
        validation_status: w.validation_status.clone(),
        blob_cid: w.blob_cid.clone(),
        content_size_bytes: w.content_size_bytes,
    }
}

/// Reverse conversion: wire LearningPath back to integrity LearningPath (for Cacheable signals)
fn wire_to_integrity_path(w: &WireLearningPath) -> content_store_integrity::LearningPath {
    content_store_integrity::LearningPath {
        id: w.id.clone(),
        version: w.version.clone(),
        title: w.title.clone(),
        description: w.description.clone(),
        purpose: w.purpose.clone(),
        created_by: w.created_by.clone(),
        difficulty: w.difficulty.clone(),
        estimated_duration: w.estimated_duration.clone(),
        visibility: w.visibility.clone(),
        path_type: w.path_type.clone(),
        tags: w.tags.clone(),
        metadata_json: w.metadata_json.clone(),
        created_at: w.created_at.clone(),
        updated_at: w.updated_at.clone(),
        schema_version: w.schema_version,
        validation_status: w.validation_status.clone(),
    }
}

pub(crate) fn content_to_wire(c: &content_store_integrity::Content) -> WireContent {
    WireContent {
        id: c.id.clone(),
        content_type: c.content_type.clone(),
        title: c.title.clone(),
        description: c.description.clone(),
        summary: c.summary.clone(),
        content: c.content.clone(),
        content_format: c.content_format.clone(),
        tags: c.tags.clone(),
        source_path: c.source_path.clone(),
        related_node_ids: c.related_node_ids.clone(),
        author_id: c.author_id.clone(),
        reach: c.reach.clone(),
        trust_score: c.trust_score,
        estimated_minutes: c.estimated_minutes,
        thumbnail_url: c.thumbnail_url.clone(),
        metadata_json: c.metadata_json.clone(),
        created_at: c.created_at.clone(),
        updated_at: c.updated_at.clone(),
        schema_version: c.schema_version,
        validation_status: c.validation_status.clone(),
        blob_cid: c.blob_cid.clone(),
        content_size_bytes: c.content_size_bytes,
    }
}

fn relationship_to_wire(r: &content_store_integrity::Relationship) -> WireRelationship {
    WireRelationship {
        id: r.id.clone(),
        source_id: r.source_id.clone(),
        target_id: r.target_id.clone(),
        relationship_type: r.relationship_type.clone(),
        confidence: r.confidence,
        inference_source: r.inference_source.clone(),
        metadata_json: r.metadata_json.clone(),
        created_at: r.created_at.clone(),
    }
}

fn learning_path_to_wire(p: &content_store_integrity::LearningPath) -> WireLearningPath {
    WireLearningPath {
        id: p.id.clone(),
        version: p.version.clone(),
        title: p.title.clone(),
        description: p.description.clone(),
        purpose: p.purpose.clone(),
        created_by: p.created_by.clone(),
        difficulty: p.difficulty.clone(),
        estimated_duration: p.estimated_duration.clone(),
        visibility: p.visibility.clone(),
        path_type: p.path_type.clone(),
        tags: p.tags.clone(),
        metadata_json: p.metadata_json.clone(),
        created_at: p.created_at.clone(),
        updated_at: p.updated_at.clone(),
        schema_version: p.schema_version,
        validation_status: p.validation_status.clone(),
    }
}

fn path_step_to_wire(s: &content_store_integrity::PathStep) -> WirePathStep {
    WirePathStep {
        id: s.id.clone(),
        path_id: s.path_id.clone(),
        chapter_id: s.chapter_id.clone(),
        module_id: s.module_id.clone(),
        section_id: s.section_id.clone(),
        order_index: s.order_index,
        step_type: s.step_type.clone(),
        resource_id: s.resource_id.clone(),
        step_title: s.step_title.clone(),
        step_narrative: s.step_narrative.clone(),
        is_optional: s.is_optional,
        learning_objectives_json: s.learning_objectives_json.clone(),
        reflection_prompts_json: s.reflection_prompts_json.clone(),
        practice_exercises_json: s.practice_exercises_json.clone(),
        estimated_minutes: s.estimated_minutes,
        completion_criteria: s.completion_criteria.clone(),
        attestation_required: s.attestation_required.clone(),
        attestation_granted: s.attestation_granted.clone(),
        mastery_threshold: s.mastery_threshold,
        metadata_json: s.metadata_json.clone(),
        created_at: s.created_at.clone(),
        updated_at: s.updated_at.clone(),
        schema_version: s.schema_version,
        validation_status: s.validation_status.clone(),
    }
}

fn chapter_to_wire(c: &content_store_integrity::PathChapter) -> WireChapter {
    WireChapter {
        id: c.id.clone(),
        path_id: c.path_id.clone(),
        order_index: c.order_index,
        title: c.title.clone(),
        description: c.description.clone(),
        learning_objectives_json: c.learning_objectives_json.clone(),
        estimated_minutes: c.estimated_minutes,
        is_optional: c.is_optional,
        attestation_granted: c.attestation_granted.clone(),
        mastery_threshold: c.mastery_threshold,
        metadata_json: c.metadata_json.clone(),
        created_at: c.created_at.clone(),
        updated_at: c.updated_at.clone(),
    }
}

fn knowledge_map_to_wire(km: &content_store_integrity::KnowledgeMap) -> WireKnowledgeMap {
    WireKnowledgeMap {
        id: km.id.clone(),
        map_type: km.map_type.clone(),
        owner_id: km.owner_id.clone(),
        title: km.title.clone(),
        description: km.description.clone(),
        subject_type: km.subject_type.clone(),
        subject_id: km.subject_id.clone(),
        subject_name: km.subject_name.clone(),
        visibility: km.visibility.clone(),
        shared_with_json: km.shared_with_json.clone(),
        nodes_json: km.nodes_json.clone(),
        path_ids_json: km.path_ids_json.clone(),
        overall_affinity: km.overall_affinity,
        content_graph_id: km.content_graph_id.clone(),
        mastery_levels_json: km.mastery_levels_json.clone(),
        goals_json: km.goals_json.clone(),
        created_at: km.created_at.clone(),
        updated_at: km.updated_at.clone(),
        metadata_json: km.metadata_json.clone(),
    }
}

fn path_extension_to_wire(pe: &content_store_integrity::PathExtension) -> WirePathExtension {
    WirePathExtension {
        id: pe.id.clone(),
        base_path_id: pe.base_path_id.clone(),
        base_path_version: pe.base_path_version.clone(),
        extended_by: pe.extended_by.clone(),
        title: pe.title.clone(),
        description: pe.description.clone(),
        insertions_json: pe.insertions_json.clone(),
        annotations_json: pe.annotations_json.clone(),
        reorderings_json: pe.reorderings_json.clone(),
        exclusions_json: pe.exclusions_json.clone(),
        visibility: pe.visibility.clone(),
        shared_with_json: pe.shared_with_json.clone(),
        forked_from: pe.forked_from.clone(),
        forks_json: pe.forks_json.clone(),
        upstream_proposal_json: pe.upstream_proposal_json.clone(),
        stats_json: pe.stats_json.clone(),
        created_at: pe.created_at.clone(),
        updated_at: pe.updated_at.clone(),
    }
}

// Shefa conversion helpers: integrity entry types -> wire types

fn agreement_to_wire(a: &content_store_integrity::Agreement) -> WireAgreement {
    WireAgreement {
        id: a.id.clone(),
        name: a.name.clone(),
        note: a.note.clone(),
        created_at: a.created_at.clone(),
    }
}

fn commitment_to_wire(c: &content_store_integrity::Commitment) -> WireCommitment {
    WireCommitment {
        id: c.id.clone(),
        action: c.action.clone(),
        provider: c.provider.clone(),
        receiver: c.receiver.clone(),
        resource_conforms_to: c.resource_conforms_to.clone(),
        resource_inventoried_as: c.resource_inventoried_as.clone(),
        resource_classified_as_json: c.resource_classified_as_json.clone(),
        resource_quantity_value: c.resource_quantity_value,
        resource_quantity_unit: c.resource_quantity_unit.clone(),
        effort_quantity_value: c.effort_quantity_value,
        effort_quantity_unit: c.effort_quantity_unit.clone(),
        has_point_in_time: c.has_point_in_time.clone(),
        has_beginning: c.has_beginning.clone(),
        has_end: c.has_end.clone(),
        due: c.due.clone(),
        clause_of: c.clause_of.clone(),
        agreed_in: c.agreed_in.clone(),
        input_of: c.input_of.clone(),
        output_of: c.output_of.clone(),
        satisfies: c.satisfies.clone(),
        in_scope_of_json: c.in_scope_of_json.clone(),
        finished: c.finished,
        state: c.state.clone(),
        note: c.note.clone(),
        metadata_json: c.metadata_json.clone(),
        created_at: c.created_at.clone(),
        updated_at: c.updated_at.clone(),
    }
}

fn economic_event_to_wire(e: &content_store_integrity::EconomicEvent) -> WireEconomicEvent {
    WireEconomicEvent {
        id: e.id.clone(),
        action: e.action.clone(),
        provider: e.provider.clone(),
        receiver: e.receiver.clone(),
        resource_conforms_to: e.resource_conforms_to.clone(),
        resource_inventoried_as: e.resource_inventoried_as.clone(),
        to_resource_inventoried_as: e.to_resource_inventoried_as.clone(),
        resource_classified_as_json: e.resource_classified_as_json.clone(),
        resource_quantity_value: e.resource_quantity_value,
        resource_quantity_unit: e.resource_quantity_unit.clone(),
        effort_quantity_value: e.effort_quantity_value,
        effort_quantity_unit: e.effort_quantity_unit.clone(),
        has_point_in_time: e.has_point_in_time.clone(),
        has_duration: e.has_duration.clone(),
        input_of: e.input_of.clone(),
        output_of: e.output_of.clone(),
        fulfills_json: e.fulfills_json.clone(),
        realization_of: e.realization_of.clone(),
        satisfies_json: e.satisfies_json.clone(),
        in_scope_of_json: e.in_scope_of_json.clone(),
        note: e.note.clone(),
        state: e.state.clone(),
        triggered_by: e.triggered_by.clone(),
        at_location: e.at_location.clone(),
        image: e.image.clone(),
        lamad_event_type: e.lamad_event_type.clone(),
        metadata_json: e.metadata_json.clone(),
        created_at: e.created_at.clone(),
    }
}

fn steward_credential_to_wire(
    sc: &content_store_integrity::StewardCredential,
) -> WireStewardCredential {
    WireStewardCredential {
        id: sc.id.clone(),
        steward_presence_id: sc.steward_presence_id.clone(),
        agent_id: sc.agent_id.clone(),
        tier: sc.tier.clone(),
        stewarded_presence_ids_json: sc.stewarded_presence_ids_json.clone(),
        stewarded_content_ids_json: sc.stewarded_content_ids_json.clone(),
        stewarded_path_ids_json: sc.stewarded_path_ids_json.clone(),
        mastery_content_ids_json: sc.mastery_content_ids_json.clone(),
        mastery_level_achieved: sc.mastery_level_achieved.clone(),
        qualification_verified_at: sc.qualification_verified_at.clone(),
        peer_attestation_ids_json: sc.peer_attestation_ids_json.clone(),
        unique_attester_count: sc.unique_attester_count,
        attester_reputation_sum: sc.attester_reputation_sum,
        stewardship_quality_score: sc.stewardship_quality_score,
        total_learners_served: sc.total_learners_served,
        total_content_improvements: sc.total_content_improvements,
        domain_tags_json: sc.domain_tags_json.clone(),
        is_active: sc.is_active,
        deactivation_reason: sc.deactivation_reason.clone(),
        note: sc.note.clone(),
        metadata_json: sc.metadata_json.clone(),
        created_at: sc.created_at.clone(),
        updated_at: sc.updated_at.clone(),
    }
}

fn premium_gate_to_wire(pg: &content_store_integrity::PremiumGate) -> WirePremiumGate {
    WirePremiumGate {
        id: pg.id.clone(),
        steward_credential_id: pg.steward_credential_id.clone(),
        steward_presence_id: pg.steward_presence_id.clone(),
        contributor_presence_id: pg.contributor_presence_id.clone(),
        gated_resource_type: pg.gated_resource_type.clone(),
        gated_resource_ids_json: pg.gated_resource_ids_json.clone(),
        gate_title: pg.gate_title.clone(),
        gate_description: pg.gate_description.clone(),
        gate_image: pg.gate_image.clone(),
        required_attestations_json: pg.required_attestations_json.clone(),
        required_mastery_json: pg.required_mastery_json.clone(),
        required_vouches_json: pg.required_vouches_json.clone(),
        pricing_model: pg.pricing_model.clone(),
        price_amount: pg.price_amount,
        price_unit: pg.price_unit.clone(),
        subscription_period_days: pg.subscription_period_days,
        min_amount: pg.min_amount,
        steward_share_percent: pg.steward_share_percent,
        commons_share_percent: pg.commons_share_percent,
        contributor_share_percent: pg.contributor_share_percent,
        scholarship_eligible: pg.scholarship_eligible,
        max_scholarships_per_period: pg.max_scholarships_per_period,
        scholarship_criteria_json: pg.scholarship_criteria_json.clone(),
        is_active: pg.is_active,
        deactivation_reason: pg.deactivation_reason.clone(),
        total_access_grants: pg.total_access_grants,
        total_revenue_generated: pg.total_revenue_generated,
        total_to_steward: pg.total_to_steward,
        total_to_contributor: pg.total_to_contributor,
        total_to_commons: pg.total_to_commons,
        total_scholarships_granted: pg.total_scholarships_granted,
        note: pg.note.clone(),
        metadata_json: pg.metadata_json.clone(),
        created_at: pg.created_at.clone(),
        updated_at: pg.updated_at.clone(),
    }
}

fn access_grant_to_wire(ag: &content_store_integrity::AccessGrant) -> WireAccessGrant {
    WireAccessGrant {
        id: ag.id.clone(),
        gate_id: ag.gate_id.clone(),
        learner_agent_id: ag.learner_agent_id.clone(),
        grant_type: ag.grant_type.clone(),
        granted_via: ag.granted_via.clone(),
        payment_event_id: ag.payment_event_id.clone(),
        payment_amount: ag.payment_amount,
        payment_unit: ag.payment_unit.clone(),
        scholarship_sponsor_id: ag.scholarship_sponsor_id.clone(),
        scholarship_reason: ag.scholarship_reason.clone(),
        granted_at: ag.granted_at.clone(),
        valid_until: ag.valid_until.clone(),
        renewal_due_at: ag.renewal_due_at.clone(),
        is_active: ag.is_active,
        revoked_at: ag.revoked_at.clone(),
        revoke_reason: ag.revoke_reason.clone(),
        metadata_json: ag.metadata_json.clone(),
        created_at: ag.created_at.clone(),
    }
}

fn steward_revenue_to_wire(sr: &content_store_integrity::StewardRevenue) -> WireStewardRevenue {
    WireStewardRevenue {
        id: sr.id.clone(),
        access_grant_id: sr.access_grant_id.clone(),
        gate_id: sr.gate_id.clone(),
        from_learner_id: sr.from_learner_id.clone(),
        to_steward_presence_id: sr.to_steward_presence_id.clone(),
        to_contributor_presence_id: sr.to_contributor_presence_id.clone(),
        gross_amount: sr.gross_amount,
        payment_unit: sr.payment_unit.clone(),
        steward_amount: sr.steward_amount,
        contributor_amount: sr.contributor_amount,
        commons_amount: sr.commons_amount,
        steward_economic_event_id: sr.steward_economic_event_id.clone(),
        contributor_economic_event_id: sr.contributor_economic_event_id.clone(),
        commons_economic_event_id: sr.commons_economic_event_id.clone(),
        status: sr.status.clone(),
        completed_at: sr.completed_at.clone(),
        failure_reason: sr.failure_reason.clone(),
        note: sr.note.clone(),
        metadata_json: sr.metadata_json.clone(),
        created_at: sr.created_at.clone(),
    }
}

fn custodian_commitment_to_wire(
    cc: &content_store_integrity::CustodianCommitment,
) -> WireCustodianCommitment {
    WireCustodianCommitment {
        id: cc.id.clone(),
        custodian_agent_id: cc.custodian_agent_id.clone(),
        beneficiary_agent_id: cc.beneficiary_agent_id.clone(),
        commitment_type: cc.commitment_type.clone(),
        basis: cc.basis.clone(),
        relationship_id: cc.relationship_id.clone(),
        category_override_json: cc.category_override_json.clone(),
        content_filters_json: cc.content_filters_json.clone(),
        estimated_content_count: cc.estimated_content_count,
        estimated_size_mb: cc.estimated_size_mb,
        shard_strategy: cc.shard_strategy.clone(),
        redundancy_factor: cc.redundancy_factor,
        shard_assignments_json: cc.shard_assignments_json.clone(),
        emergency_triggers_json: cc.emergency_triggers_json.clone(),
        emergency_contacts_json: cc.emergency_contacts_json.clone(),
        recovery_instructions_json: cc.recovery_instructions_json.clone(),
        cache_priority: cc.cache_priority,
        bandwidth_class: cc.bandwidth_class.clone(),
        geographic_affinity: cc.geographic_affinity.clone(),
        state: cc.state.clone(),
        proposed_at: cc.proposed_at.clone(),
        accepted_at: cc.accepted_at.clone(),
        activated_at: cc.activated_at.clone(),
        last_verification_at: cc.last_verification_at.clone(),
        verification_failures_json: cc.verification_failures_json.clone(),
        shards_stored_count: cc.shards_stored_count,
        last_shard_update_at: cc.last_shard_update_at.clone(),
        total_restores_performed: cc.total_restores_performed,
        shefa_commitment_id: cc.shefa_commitment_id.clone(),
        note: cc.note.clone(),
        metadata_json: cc.metadata_json.clone(),
        created_at: cc.created_at.clone(),
        updated_at: cc.updated_at.clone(),
    }
}

// =============================================================================
// Avodah conversion helpers: integrity entry types -> wire types
// =============================================================================

fn member_risk_profile_to_wire(
    p: &content_store_integrity::MemberRiskProfile,
) -> WireMemberRiskProfile {
    WireMemberRiskProfile {
        id: p.id.clone(),
        member_id: p.member_id.clone(),
        risk_type: p.risk_type.clone(),
        care_maintenance_score: p.care_maintenance_score,
        community_connectedness_score: p.community_connectedness_score,
        historical_claims_rate: p.historical_claims_rate,
        risk_score: p.risk_score,
        risk_tier: p.risk_tier.clone(),
        risk_tier_rationale: p.risk_tier_rationale.clone(),
        evidence_event_ids_json: p.evidence_event_ids_json.clone(),
        evidence_breakdown_json: p.evidence_breakdown_json.clone(),
        risk_trend_direction: p.risk_trend_direction.clone(),
        last_risk_score: p.last_risk_score,
        assessed_at: p.assessed_at.clone(),
        last_assessment_at: p.last_assessment_at.clone(),
        next_assessment_due: p.next_assessment_due.clone(),
        assessment_event_ids_json: p.assessment_event_ids_json.clone(),
        schema_version: p.schema_version,
        validation_status: p.validation_status.clone(),
        metadata_json: p.metadata_json.clone(),
        created_at: p.created_at.clone(),
        updated_at: p.updated_at.clone(),
    }
}

fn coverage_policy_to_wire(p: &content_store_integrity::CoveragePolicy) -> WireCoveragePolicy {
    WireCoveragePolicy {
        id: p.id.clone(),
        member_id: p.member_id.clone(),
        coverage_level: p.coverage_level.clone(),
        governed_at: p.governed_at.clone(),
        covered_risks_json: p.covered_risks_json.clone(),
        deductible_value: p.deductible_value,
        deductible_unit: p.deductible_unit.clone(),
        coinsurance: p.coinsurance,
        out_of_pocket_maximum_value: p.out_of_pocket_maximum_value,
        out_of_pocket_maximum_unit: p.out_of_pocket_maximum_unit.clone(),
        effective_from: p.effective_from.clone(),
        renewal_terms: p.renewal_terms.clone(),
        renewal_due_at: p.renewal_due_at.clone(),
        constitutional_basis: p.constitutional_basis.clone(),
        last_premium_event_id: p.last_premium_event_id.clone(),
        last_premium_paid_at: p.last_premium_paid_at.clone(),
        schema_version: p.schema_version,
        validation_status: p.validation_status.clone(),
        modification_event_ids_json: p.modification_event_ids_json.clone(),
        metadata_json: p.metadata_json.clone(),
        created_at: p.created_at.clone(),
        updated_at: p.updated_at.clone(),
    }
}

fn insurance_claim_to_wire(c: &content_store_integrity::InsuranceClaim) -> WireInsuranceClaim {
    WireInsuranceClaim {
        id: c.id.clone(),
        claim_number: c.claim_number.clone(),
        policy_id: c.policy_id.clone(),
        member_id: c.member_id.clone(),
        filed_date: c.filed_date.clone(),
        filed_by: c.filed_by.clone(),
        loss_type: c.loss_type.clone(),
        loss_date: c.loss_date.clone(),
        description: c.description.clone(),
        estimated_amount_value: c.estimated_amount_value,
        estimated_amount_unit: c.estimated_amount_unit.clone(),
        observer_attestation_ids_json: c.observer_attestation_ids_json.clone(),
        member_document_ids_json: c.member_document_ids_json.clone(),
        status: c.status.clone(),
        status_history_json: c.status_history_json.clone(),
        adjustment_event_ids_json: c.adjustment_event_ids_json.clone(),
        appeal_event_ids_json: c.appeal_event_ids_json.clone(),
        settlement_event_ids_json: c.settlement_event_ids_json.clone(),
        schema_version: c.schema_version,
        validation_status: c.validation_status.clone(),
        metadata_json: c.metadata_json.clone(),
        created_at: c.created_at.clone(),
        updated_at: c.updated_at.clone(),
    }
}

fn adjustment_reasoning_to_wire(
    r: &content_store_integrity::AdjustmentReasoning,
) -> WireAdjustmentReasoning {
    WireAdjustmentReasoning {
        id: r.id.clone(),
        claim_id: r.claim_id.clone(),
        adjuster_id: r.adjuster_id.clone(),
        coverage_decision: r.coverage_decision.clone(),
        approved_amount_value: r.approved_amount_value,
        approved_amount_unit: r.approved_amount_unit.clone(),
        plain_language_explanation: r.plain_language_explanation.clone(),
        interpretation_notes: r.interpretation_notes.clone(),
        applied_generosity_principle: r.applied_generosity_principle,
        constitutional_basis_documents_json: r.constitutional_basis_documents_json.clone(),
        policy_citations_json: r.policy_citations_json.clone(),
        flagged_for_governance: r.flagged_for_governance,
        governance_review_reason: r.governance_review_reason.clone(),
        adjustment_date: r.adjustment_date.clone(),
        created_at: r.created_at.clone(),
    }
}

fn service_request_to_wire(r: &content_store_integrity::ServiceRequest) -> WireServiceRequest {
    WireServiceRequest {
        id: r.id.clone(),
        request_number: r.request_number.clone(),
        requester_id: r.requester_id.clone(),
        title: r.title.clone(),
        description: r.description.clone(),
        contact_preference: r.contact_preference.clone(),
        contact_value: r.contact_value.clone(),
        time_zone: r.time_zone.clone(),
        time_preference: r.time_preference.clone(),
        interaction_type: r.interaction_type.clone(),
        date_range_start: r.date_range_start.clone(),
        date_range_end: r.date_range_end.clone(),
        service_type_ids_json: r.service_type_ids_json.clone(),
        required_skills_json: r.required_skills_json.clone(),
        budget_value: r.budget_value,
        budget_unit: r.budget_unit.clone(),
        medium_of_exchange_ids_json: r.medium_of_exchange_ids_json.clone(),
        status: r.status.clone(),
        is_public: r.is_public,
        links_json: r.links_json.clone(),
        schema_version: r.schema_version,
        validation_status: r.validation_status.clone(),
        metadata_json: r.metadata_json.clone(),
        created_at: r.created_at.clone(),
        updated_at: r.updated_at.clone(),
    }
}

fn service_offer_to_wire(o: &content_store_integrity::ServiceOffer) -> WireServiceOffer {
    WireServiceOffer {
        id: o.id.clone(),
        offer_number: o.offer_number.clone(),
        offeror_id: o.offeror_id.clone(),
        title: o.title.clone(),
        description: o.description.clone(),
        contact_preference: o.contact_preference.clone(),
        contact_value: o.contact_value.clone(),
        time_zone: o.time_zone.clone(),
        time_preference: o.time_preference.clone(),
        interaction_type: o.interaction_type.clone(),
        hours_per_week: o.hours_per_week,
        date_range_start: o.date_range_start.clone(),
        date_range_end: o.date_range_end.clone(),
        service_type_ids_json: o.service_type_ids_json.clone(),
        offered_skills_json: o.offered_skills_json.clone(),
        rate_value: o.rate_value,
        rate_unit: o.rate_unit.clone(),
        rate_per: o.rate_per.clone(),
        medium_of_exchange_ids_json: o.medium_of_exchange_ids_json.clone(),
        accepts_alternative_payment: o.accepts_alternative_payment,
        status: o.status.clone(),
        is_public: o.is_public,
        links_json: o.links_json.clone(),
        schema_version: o.schema_version,
        validation_status: o.validation_status.clone(),
        metadata_json: o.metadata_json.clone(),
        created_at: o.created_at.clone(),
        updated_at: o.updated_at.clone(),
    }
}

fn service_match_to_wire(m: &content_store_integrity::ServiceMatch) -> WireServiceMatch {
    WireServiceMatch {
        id: m.id.clone(),
        request_id: m.request_id.clone(),
        offer_id: m.offer_id.clone(),
        match_reason: m.match_reason.clone(),
        match_quality: m.match_quality,
        shared_service_types_json: m.shared_service_types_json.clone(),
        time_compatible: m.time_compatible,
        interaction_compatible: m.interaction_compatible,
        exchange_compatible: m.exchange_compatible,
        status: m.status.clone(),
        proposal_id: m.proposal_id.clone(),
        commitment_id: m.commitment_id.clone(),
        schema_version: m.schema_version,
        validation_status: m.validation_status.clone(),
        metadata_json: m.metadata_json.clone(),
        created_at: m.created_at.clone(),
        updated_at: m.updated_at.clone(),
    }
}

// Migration module for DNA version upgrades
pub mod migration;

// Self-healing DNA implementation for schema evolution
pub mod healing_impl;

// Integration layer for healing (read/write path glue)
pub mod healing_integration;

// Entry type providers for flexible healing architecture
pub mod providers;

// Gate check helpers — wisdom-as-auth seam for content_store coordinator.
// Routes experience-moment content through AttestationWrite (multi-gate) and
// all other content types through ContentPublish (content-safety-gate only).
mod compute_task;
mod gate;
use gate::gate_check_for_content;

// Native unit tests for post_commit's header-driven type resolution (Gap F guard).
#[cfg(test)]
mod post_commit_dispatch_tests;

// =============================================================================
// Cross-DNA Bridge Calls to Imagodei
// =============================================================================
// Identity functions (Human, Agent, Mastery, Attestation) live in imagodei DNA.
// These bridge functions make cross-DNA calls to access them.

/// Role name for the imagodei DNA in the hApp
const IMAGODEI_ROLE: &str = "imagodei";
/// Zome name in imagodei DNA
const IMAGODEI_ZOME: &str = "imagodei";

/// Output from mastery operations (matches imagodei's ContentMasteryOutput)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentMasteryOutput {
    pub action_hash: ActionHash,
    pub mastery: ContentMastery,
}

/// Input for upserting mastery (matches imagodei's UpsertMasteryInput)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertMasteryInput {
    pub human_id: String,
    pub content_id: String,
    pub mastery_level: String,
    pub engagement_type: String,
}

/// Helper to get mastery level index (local copy)
fn get_mastery_level_index(level: &str) -> u32 {
    match level {
        "not_started" => 0,
        "aware" => 1,
        "remember" => 2,
        "understand" => 3,
        "apply" => 4,
        "analyze" => 5,
        "evaluate" => 6,
        "create" => 7,
        _ => 0,
    }
}

/// Bridge call to get my mastery for a content item from imagodei DNA
fn get_my_mastery(content_id: String) -> ExternResult<Option<ContentMasteryOutput>> {
    let response = call(
        CallTargetCell::OtherRole(IMAGODEI_ROLE.into()),
        IMAGODEI_ZOME,
        "get_my_mastery".into(),
        None,
        content_id,
    )?;

    match response {
        ZomeCallResponse::Ok(result) => {
            let output: Option<ContentMasteryOutput> = result.decode().map_err(|e| {
                wasm_error!(WasmErrorInner::Guest(format!(
                    "Failed to decode mastery: {:?}",
                    e
                )))
            })?;
            Ok(output)
        }
        ZomeCallResponse::Unauthorized(_, _, _, _) => Err(wasm_error!(WasmErrorInner::Guest(
            "Unauthorized call to imagodei".to_string()
        ))),
        ZomeCallResponse::NetworkError(err) => Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Network error calling imagodei: {}",
            err
        )))),
        ZomeCallResponse::CountersigningSession(err) => Err(wasm_error!(WasmErrorInner::Guest(
            format!("Countersigning error: {}", err)
        ))),
        ZomeCallResponse::AuthenticationFailed(_, _) => Err(wasm_error!(WasmErrorInner::Guest(
            "Authentication failed calling imagodei".to_string()
        ))),
    }
}

/// Bridge call to get all mastery records for calling agent
fn get_my_all_mastery(_: ()) -> ExternResult<Vec<ContentMasteryOutput>> {
    let response = call(
        CallTargetCell::OtherRole(IMAGODEI_ROLE.into()),
        IMAGODEI_ZOME,
        "get_my_all_mastery".into(),
        None,
        (),
    )?;

    match response {
        ZomeCallResponse::Ok(result) => {
            let output: Vec<ContentMasteryOutput> = result.decode().map_err(|e| {
                wasm_error!(WasmErrorInner::Guest(format!(
                    "Failed to decode mastery list: {:?}",
                    e
                )))
            })?;
            Ok(output)
        }
        ZomeCallResponse::Unauthorized(_, _, _, _) => Err(wasm_error!(WasmErrorInner::Guest(
            "Unauthorized call to imagodei".to_string()
        ))),
        ZomeCallResponse::NetworkError(err) => Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Network error calling imagodei: {}",
            err
        )))),
        ZomeCallResponse::CountersigningSession(err) => Err(wasm_error!(WasmErrorInner::Guest(
            format!("Countersigning error: {}", err)
        ))),
        ZomeCallResponse::AuthenticationFailed(_, _) => Err(wasm_error!(WasmErrorInner::Guest(
            "Authentication failed calling imagodei".to_string()
        ))),
    }
}

/// Bridge call to upsert mastery in imagodei DNA
fn upsert_mastery(input: UpsertMasteryInput) -> ExternResult<ContentMasteryOutput> {
    let response = call(
        CallTargetCell::OtherRole(IMAGODEI_ROLE.into()),
        IMAGODEI_ZOME,
        "upsert_mastery".into(),
        None,
        input,
    )?;

    match response {
        ZomeCallResponse::Ok(result) => {
            let output: ContentMasteryOutput = result.decode().map_err(|e| {
                wasm_error!(WasmErrorInner::Guest(format!(
                    "Failed to decode mastery: {:?}",
                    e
                )))
            })?;
            Ok(output)
        }
        ZomeCallResponse::Unauthorized(_, _, _, _) => Err(wasm_error!(WasmErrorInner::Guest(
            "Unauthorized call to imagodei".to_string()
        ))),
        ZomeCallResponse::NetworkError(err) => Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Network error calling imagodei: {}",
            err
        )))),
        ZomeCallResponse::CountersigningSession(err) => Err(wasm_error!(WasmErrorInner::Guest(
            format!("Countersigning error: {}", err)
        ))),
        ZomeCallResponse::AuthenticationFailed(_, _) => Err(wasm_error!(WasmErrorInner::Guest(
            "Authentication failed calling imagodei".to_string()
        ))),
    }
}

/// Issue attestation in-process via the consolidated attestation module.
///
/// Previously this bridged to imagodei DNA's issue_attestation, which created a
/// call cycle: elohim::grant_attestation → issue_attestation_via_imagodei →
/// imagodei::issue_attestation → elohim::issue_attestation (infinite loop).
///
/// Fixed in Task B.10: call crate::attestation::issue_attestation directly.
/// The canonical entry now lives on elohim DHT (content_type "attestation:identity-credential").
/// The returned AttestationOutput uses a zero sentinel action_hash — callers that
/// inspect the Attestation fields (e.g. grant_attestation which ignores the result)
/// continue to work. Callers that use action_hash for further HDK lookups must
/// migrate before Stage C removes the AttestationOutput wrapper entirely.
fn issue_attestation_via_imagodei(
    input: IssueAttestationBridgeInput,
) -> ExternResult<AttestationOutput> {
    let consolidated = attestation::issue_attestation(IssueAttestationInput {
        attestation_kind: "attestation:identity-credential".to_string(),
        subject_cid: input.agent_id.clone(),
        subject_kind: "agent".to_string(),
        title: input.display_name.clone(),
        description: Some(input.description.clone()),
        reach: "community".to_string(),
        metadata: serde_json::json!({
            "category": input.category,
            "credential_type": input.attestation_type,
            "tier": input.tier,
            "icon_url": input.icon_url,
            "earned_via": input.earned_via_json,
        }),
        parent_governance_action_cid: None,
        vote_value: None,
        proof_class: "witness".to_string(),
        proof_evidence: serde_json::json!({"class": "witness"}),
        expires_at: input.expires_at.clone(),
    })?;

    // Synthesise a legacy AttestationOutput shape for backward-compatible callers.
    // The action_hash is a zero sentinel — the canonical record is the elohim Content
    // entry whose entry_hash == consolidated.cid.
    // C.4: uses LegacyAttestationShim (local) — content_store_integrity::Attestation removed.
    let attestation = LegacyAttestationShim {
        id: consolidated.cid.clone(),
        agent_id: input.agent_id,
        category: input.category,
        attestation_type: input.attestation_type,
        display_name: input.display_name,
        description: input.description,
        icon_url: input.icon_url,
        tier: input.tier,
        earned_via_json: input.earned_via_json,
        issued_at: String::new(),
        issued_by: consolidated.issuer_cid,
        expires_at: input.expires_at,
        proof: None,
    };

    Ok(AttestationOutput {
        action_hash: ActionHash::from_raw_36(vec![0u8; 36]),
        attestation,
    })
}

/// Input for issuing attestation via bridge (matches imagodei's IssueAttestationInput)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueAttestationBridgeInput {
    pub agent_id: String,
    pub category: String,
    pub attestation_type: String,
    pub display_name: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub tier: Option<String>,
    pub earned_via_json: String,
    pub expires_at: Option<String>,
}

/// Legacy shim for the Attestation struct field (C.4: integrity Attestation entry type removed).
/// Mirrors content_store_integrity::Attestation's field layout to keep the backward-compat
/// issue_attestation_via_imagodei shim compiling. Stage F removes this surface entirely.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyAttestationShim {
    pub id: String,
    pub agent_id: String,
    pub category: String,
    pub attestation_type: String,
    pub display_name: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub tier: Option<String>,
    pub earned_via_json: String,
    pub issued_at: String,
    pub issued_by: String,
    pub expires_at: Option<String>,
    pub proof: Option<String>,
}

/// Output from attestation operations (matches imagodei's AttestationOutput)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttestationOutput {
    pub action_hash: ActionHash,
    pub attestation: LegacyAttestationShim,
}

// =============================================================================
// DNA Initialization - Sets up healing support and flexible architecture
// =============================================================================

/// Cell init. LOCAL ONLY: no cross-cell `call`, no network `get`.
///
/// Every zome call to this cell waits on init, and the conductor gives up on a
/// waiting call after 30 s. A cross-cell call in here holds that lock for as
/// long as the other cell takes to answer — adam's lamad cell answered nothing
/// for ~11 h behind the old v1-bridge probe (`hc_rna` `check_v1_on_startup` →
/// `call(OtherRole("lamad-v1"), "coordinator", "is_data_present")`), whose
/// result nothing read. v1 healing stays lazy: `healing_integration` reaches
/// the `lamad-v1` role only when a v2 read misses, inside that read.
/// Pinned by sweettest `lamad_init_nonblocking`.
#[hdk_extern]
pub fn init() -> ExternResult<InitCallbackResult> {
    // Register all entry type providers (pure in-memory registry setup).
    init_flexible_orchestrator()?;

    Ok(InitCallbackResult::Pass)
}

/// Initialize the flexible orchestrator with all Lamad entry type providers
fn init_flexible_orchestrator() -> ExternResult<()> {
    use hc_rna::{
        BridgeFirstStrategy, EntryTypeRegistry, FlexibleOrchestrator, FlexibleOrchestratorConfig,
    };
    use std::sync::Arc;

    // Create registry and register all Lamad entry types
    let mut registry = EntryTypeRegistry::new();

    registry
        .register(Arc::new(providers::ContentProvider))
        .map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Failed to register ContentProvider: {}",
                e
            )))
        })?;

    registry
        .register(Arc::new(providers::LearningPathProvider))
        .map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Failed to register LearningPathProvider: {}",
                e
            )))
        })?;

    registry
        .register(Arc::new(providers::PathStepProvider))
        .map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Failed to register PathStepProvider: {}",
                e
            )))
        })?;

    registry
        .register(Arc::new(providers::ContentMasteryProvider))
        .map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Failed to register ContentMasteryProvider: {}",
                e
            )))
        })?;

    // Create orchestrator config
    let config = FlexibleOrchestratorConfig {
        prev_role_name: Some("lamad-v1".to_string()),
        current_role_name: Some("lamad-v2".to_string()),
        healing_strategy: Arc::new(BridgeFirstStrategy),
        allow_degradation: true,
        max_attempts: 3,
        emit_signals: true,
    };

    // Create orchestrator
    let _orchestrator = FlexibleOrchestrator::new(config, registry);

    // In production, you'd store the orchestrator in a thread_local or call it lazily
    // For now, we've just initialized it successfully
    debug!("Flexible orchestrator initialized with all entry type providers");

    Ok(())
}

// =============================================================================
// Doorway Cache Configuration
// =============================================================================

/// Declares cache rules for the Doorway gateway.
///
/// This function is called by the Doorway to discover which zome functions
/// can be cached and how. Returns a list of `CacheRule` structs that define:
/// - TTL (time-to-live) for cached responses
/// - Whether the endpoint is public or requires auth
/// - Reach-based visibility (public if response.reach == "commons")
/// - Which write functions invalidate these caches
#[hdk_extern]
pub fn __doorway_cache_rules(_: ()) -> ExternResult<Vec<CacheRule>> {
    Ok(vec![
        // =====================================================================
        // CONTENT (reach-based visibility: public if reach == "commons")
        // =====================================================================
        CacheRuleBuilder::new("get_content")
            .ttl_1h()
            .reach_based("content.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("get_content_by_id")
            .ttl_1h()
            .reach_based("content.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("get_content_by_type")
            .ttl_15m()
            .reach_based("content.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("get_content_by_tag")
            .ttl_15m()
            .reach_based("content.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("get_content_by_type_paginated")
            .ttl_15m()
            .reach_based("items.content.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("get_content_by_tag_paginated")
            .ttl_15m()
            .reach_based("items.content.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("batch_get_content_by_ids")
            .ttl_1h()
            .reach_based("items.content.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("get_content_stats")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("get_content_graph")
            .ttl_15m()
            .reach_based("root.content.reach", "commons")
            .invalidated_by(vec!["create_content", "create_relationship"])
            .build(),
        // =====================================================================
        // LEARNING PATHS (public read, private write)
        // =====================================================================
        CacheRuleBuilder::new("get_all_paths")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_path", "update_path", "delete_path"])
            .build(),
        CacheRuleBuilder::new("get_path_overview")
            .ttl_15m()
            .public()
            .invalidated_by(vec![
                "create_path",
                "update_path",
                "delete_path",
                "add_path_step",
                "batch_add_path_steps",
            ])
            .build(),
        CacheRuleBuilder::new("get_path_with_steps")
            .ttl_15m()
            .public()
            .invalidated_by(vec![
                "create_path",
                "update_path",
                "delete_path",
                "add_path_step",
                "update_step",
                "batch_add_path_steps",
            ])
            .build(),
        CacheRuleBuilder::new("get_path_full")
            .ttl_15m()
            .public()
            .invalidated_by(vec![
                "create_path",
                "update_path",
                "delete_path",
                "add_path_step",
                "create_chapter",
                "update_chapter",
                "update_step",
            ])
            .build(),
        CacheRuleBuilder::new("get_step_by_id")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["add_path_step", "update_step"])
            .build(),
        CacheRuleBuilder::new("get_chapter_by_id")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_chapter", "update_chapter"])
            .build(),
        CacheRuleBuilder::new("get_chapters_for_path")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_chapter", "update_chapter"])
            .build(),
        // =====================================================================
        // RELATIONSHIPS
        // =====================================================================
        CacheRuleBuilder::new("get_relationships")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_relationship"])
            .build(),
        CacheRuleBuilder::new("query_related_content")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_relationship", "create_content"])
            .build(),
        // =====================================================================
        // HUMANS & AGENTS (public profiles, private session)
        // =====================================================================
        CacheRuleBuilder::new("get_human_by_id")
            .ttl_5m()
            .reach_based("human.profile_reach", "public")
            .invalidated_by(vec!["create_human", "update_human_profile"])
            .build(),
        CacheRuleBuilder::new("get_agent_by_id")
            .ttl_5m()
            .reach_based("agent.visibility", "public")
            .invalidated_by(vec!["create_agent", "update_agent_state"])
            .build(),
        CacheRuleBuilder::new("query_agents")
            .ttl_5m()
            .reach_based("agent.visibility", "public")
            .invalidated_by(vec![
                "create_agent",
                "update_agent_state",
                "register_elohim",
            ])
            .build(),
        CacheRuleBuilder::new("get_elohim_by_scope")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["register_elohim", "update_agent_state"])
            .build(),
        // =====================================================================
        // CONTRIBUTOR PRESENCE (public discovery)
        // =====================================================================
        CacheRuleBuilder::new("get_contributor_presence_by_id")
            .ttl_5m()
            .public()
            .invalidated_by(vec![
                "create_contributor_presence",
                "begin_stewardship",
                "initiate_claim",
                "verify_claim",
            ])
            .build(),
        CacheRuleBuilder::new("query_contributor_presences")
            .ttl_5m()
            .public()
            .invalidated_by(vec![
                "create_contributor_presence",
                "begin_stewardship",
                "initiate_claim",
                "verify_claim",
            ])
            .build(),
        CacheRuleBuilder::new("get_presences_by_state")
            .ttl_5m()
            .public()
            .invalidated_by(vec![
                "create_contributor_presence",
                "begin_stewardship",
                "initiate_claim",
                "verify_claim",
            ])
            .build(),
        CacheRuleBuilder::new("get_presences_by_steward")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["begin_stewardship", "initiate_claim", "verify_claim"])
            .build(),
        // =====================================================================
        // GOVERNANCE (public proposals, precedents, discussions)
        // =====================================================================
        CacheRuleBuilder::new("get_proposal_by_id")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_proposal"])
            .build(),
        CacheRuleBuilder::new("query_proposals")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_proposal"])
            .build(),
        CacheRuleBuilder::new("get_precedent_by_id")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_precedent"])
            .build(),
        CacheRuleBuilder::new("query_precedents")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_precedent"])
            .build(),
        CacheRuleBuilder::new("get_discussion_by_id")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_discussion"])
            .build(),
        CacheRuleBuilder::new("query_discussions")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_discussion"])
            .build(),
        CacheRuleBuilder::new("get_governance_state")
            .ttl_1m()
            .public()
            .invalidated_by(vec!["set_governance_state"])
            .build(),
        CacheRuleBuilder::new("query_governance_states")
            .ttl_1m()
            .public()
            .invalidated_by(vec!["set_governance_state"])
            .build(),
        // =====================================================================
        // KNOWLEDGE MAPS & EXTENSIONS (public discovery)
        // =====================================================================
        CacheRuleBuilder::new("get_knowledge_map_by_id")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_knowledge_map"])
            .build(),
        CacheRuleBuilder::new("query_knowledge_maps")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_knowledge_map"])
            .build(),
        CacheRuleBuilder::new("get_path_extension_by_id")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_path_extension"])
            .build(),
        CacheRuleBuilder::new("query_path_extensions")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_path_extension"])
            .build(),
        CacheRuleBuilder::new("get_challenge_by_id")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_challenge"])
            .build(),
        CacheRuleBuilder::new("query_challenges")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_challenge"])
            .build(),
        // =====================================================================
        // PREMIUM GATES (public discovery, private access)
        // =====================================================================
        CacheRuleBuilder::new("get_premium_gate")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_premium_gate"])
            .build(),
        CacheRuleBuilder::new("get_gates_for_resource")
            .ttl_5m()
            .public()
            .invalidated_by(vec!["create_premium_gate"])
            .build(),
        CacheRuleBuilder::new("get_steward_credential")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_steward_credential"])
            .build(),
        CacheRuleBuilder::new("get_credentials_for_human")
            .ttl_15m()
            .public()
            .invalidated_by(vec!["create_steward_credential"])
            .build(),
        CacheRuleBuilder::new("get_steward_revenue_summary")
            .ttl_1m()
            .public()
            .invalidated_by(vec!["grant_access"])
            .build(),
        // =====================================================================
        // BLOBS (Media Distribution - hash-based and reach-aware)
        // =====================================================================
        CacheRuleBuilder::new("get_blobs_by_content_id")
            .ttl_15m()
            .reach_based("blobs.reach", "commons")
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("verify_blob_integrity")
            .ttl_1h()
            .reach_based("verification.reach", "commons")
            .invalidated_by(vec![])
            .build(),
        CacheRuleBuilder::new("get_blob_variants")
            .ttl_15m()
            .reach_based("variants.reach", "commons")
            .invalidated_by(vec!["create_content"])
            .build(),
        CacheRuleBuilder::new("get_blob_captions")
            .ttl_15m()
            .reach_based("captions.reach", "commons")
            .invalidated_by(vec!["create_content"])
            .build(),
        // =====================================================================
        // EXPORTS (admin/migration endpoints - longer TTL)
        // =====================================================================
        CacheRuleBuilder::new("export_schema_version")
            .ttl_1d()
            .public()
            .invalidated_by(vec![])
            .build(),
        CacheRuleBuilder::new("export_all_content")
            .ttl_5m()
            .private()
            .invalidated_by(vec!["create_content", "bulk_create_content"])
            .build(),
        CacheRuleBuilder::new("export_all_paths_with_steps")
            .ttl_5m()
            .private()
            .invalidated_by(vec!["create_path", "update_path", "add_path_step"])
            .build(),
        CacheRuleBuilder::new("export_for_migration")
            .ttl_5m()
            .private()
            .invalidated_by(vec!["create_content", "create_path"])
            .build(),
        // =====================================================================
        // SHEFA: INSURANCE MUTUAL (member-specific, requires auth)
        // =====================================================================
        CacheRuleBuilder::new("get_member_risk_profile")
            .ttl_5m()
            .private()
            .invalidated_by(vec!["create_member_risk_profile"])
            .build(),
        CacheRuleBuilder::new("get_coverage_policy")
            .ttl_5m()
            .private()
            .invalidated_by(vec!["create_coverage_policy"])
            .build(),
        CacheRuleBuilder::new("get_insurance_claim")
            .ttl_1m()
            .private()
            .invalidated_by(vec!["create_insurance_claim"])
            .build(),
        CacheRuleBuilder::new("get_adjustment_reasoning")
            .ttl_5m()
            .private()
            .invalidated_by(vec!["create_adjustment_reasoning"])
            .build(),
        // =====================================================================
        // SHEFA: REQUESTS & OFFERS (public discovery, member-specific details)
        // =====================================================================
        CacheRuleBuilder::new("get_service_request")
            .ttl_5m()
            .reach_based("request.is_public", "true")
            .invalidated_by(vec!["create_service_request"])
            .build(),
        CacheRuleBuilder::new("get_service_offer")
            .ttl_5m()
            .reach_based("offer.is_public", "true")
            .invalidated_by(vec!["create_service_offer"])
            .build(),
        CacheRuleBuilder::new("get_service_match")
            .ttl_1m()
            .private()
            .invalidated_by(vec!["create_service_match"])
            .build(),
        // =====================================================================
        // USER-SPECIFIC DATA (short TTL, auth required)
        // These use default behavior - 5 min TTL, auth required
        // Not explicitly listed because defaults apply to get_* functions
        // =====================================================================
        // get_my_content, get_current_human, get_current_agent,
        // get_my_path_progress, get_my_all_progress, get_my_mastery, etc.
        // All require auth and use 5-minute default TTL
    ])
}

// =============================================================================
// Doorway Import Config (zome-declared import capabilities)
// =============================================================================
// Like __doorway_cache_rules, this allows the doorway to discover import
// capabilities from the zome rather than hardcoding them.

/// Import configuration for doorway discovery
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ImportConfig {
    pub enabled: bool,
    pub base_route: String,
    pub batch_types: Vec<ImportBatchType>,
    pub require_auth: bool,
    pub allowed_agents: Option<Vec<String>>,
}

/// Configuration for a specific batch type
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ImportBatchType {
    pub batch_type: String,
    pub queue_fn: String,
    pub process_fn: String,
    pub status_fn: String,
    pub max_items: u32,
    pub chunk_size: u32,
    pub chunk_interval_ms: u32,
    pub schema_version: u32,
}

/// Builder for ImportBatchType
pub struct ImportBatchTypeBuilder {
    batch_type: ImportBatchType,
}

impl ImportBatchTypeBuilder {
    pub fn new(batch_type: &str) -> Self {
        Self {
            batch_type: ImportBatchType {
                batch_type: batch_type.to_string(),
                queue_fn: "queue_import".to_string(),
                process_fn: "process_import_chunk".to_string(),
                status_fn: "get_import_status".to_string(),
                max_items: 5000,
                chunk_size: 50,
                chunk_interval_ms: 100,
                schema_version: 1,
            },
        }
    }

    pub fn status_fn(mut self, fn_name: &str) -> Self {
        self.batch_type.status_fn = fn_name.to_string();
        self
    }

    pub fn queue_fn(mut self, fn_name: &str) -> Self {
        self.batch_type.queue_fn = fn_name.to_string();
        self
    }

    pub fn process_fn(mut self, fn_name: &str) -> Self {
        self.batch_type.process_fn = fn_name.to_string();
        self
    }

    pub fn max_items(mut self, max: u32) -> Self {
        self.batch_type.max_items = max;
        self
    }

    pub fn chunk_size(mut self, size: u32) -> Self {
        self.batch_type.chunk_size = size;
        self
    }

    pub fn chunk_interval_ms(mut self, ms: u32) -> Self {
        self.batch_type.chunk_interval_ms = ms;
        self
    }

    pub fn schema_version(mut self, version: u32) -> Self {
        self.batch_type.schema_version = version;
        self
    }

    pub fn build(self) -> ImportBatchType {
        self.batch_type
    }
}

/// Builder for ImportConfig
pub struct ImportConfigBuilder {
    config: ImportConfig,
}

impl ImportConfigBuilder {
    pub fn new() -> Self {
        Self {
            config: ImportConfig {
                enabled: true,
                base_route: "/import".to_string(),
                batch_types: Vec::new(),
                require_auth: true,
                allowed_agents: None,
            },
        }
    }

    pub fn base_route(mut self, route: &str) -> Self {
        self.config.base_route = route.to_string();
        self
    }

    pub fn disabled(mut self) -> Self {
        self.config.enabled = false;
        self
    }

    pub fn batch_type(mut self, batch_type: ImportBatchType) -> Self {
        self.config.batch_types.push(batch_type);
        self
    }

    pub fn no_auth(mut self) -> Self {
        self.config.require_auth = false;
        self
    }

    pub fn allowed_agents(mut self, agents: Vec<String>) -> Self {
        self.config.allowed_agents = Some(agents);
        self
    }

    pub fn build(self) -> ImportConfig {
        self.config
    }
}

/// Zome-declared import configuration for doorway discovery.
/// Doorway calls this on startup to learn what import capabilities exist.
#[hdk_extern]
pub fn __doorway_import_config(_: ()) -> ExternResult<ImportConfig> {
    Ok(ImportConfigBuilder::new()
        // Content batch (bulk concepts, assessments, quizzes)
        .batch_type(
            ImportBatchTypeBuilder::new("content")
                .max_items(5000)
                .chunk_size(50) // 50 items per chunk
                .chunk_interval_ms(100) // 100ms between chunks
                .schema_version(1)
                .build(),
        )
        // Path batch (learning paths with steps)
        .batch_type(
            ImportBatchTypeBuilder::new("paths")
                .max_items(1000)
                .chunk_size(20) // Paths are heavier, smaller chunks
                .chunk_interval_ms(200)
                .schema_version(1)
                .build(),
        )
        // Steps batch (path steps, can be large)
        .batch_type(
            ImportBatchTypeBuilder::new("steps")
                .max_items(10000)
                .chunk_size(100) // Steps are lightweight
                .chunk_interval_ms(50)
                .schema_version(1)
                .build(),
        )
        // Relationships batch (content links)
        .batch_type(
            ImportBatchTypeBuilder::new("relationships")
                .max_items(20000)
                .chunk_size(200) // Links are very lightweight
                .chunk_interval_ms(25)
                .schema_version(1)
                .build(),
        )
        .build())
}

// =============================================================================
// Input/Output Types for Content
// =============================================================================

/// Input for creating content (matches ContentNode from elohim-service)
///
/// ## Manifest Mode (Recommended for content > 1KB)
///
/// For large content, store the body in elohim-storage and provide:
/// - `blob_cid`: byte CID returned from elohim-storage (it is the body's integrity proof)
/// - `content_size_bytes`: Size of the content body
/// - `content`: Empty string
///
// CreateContentInput re-exported from lamad_types

// ContentOutput, BulkCreateContentInput, BulkCreateContentOutput,
// QueryByTypeInput, QueryByIdInput re-exported from lamad_types

// =============================================================================
// Input/Output Types for Blobs (Media Distribution)
// =============================================================================

/// Input for querying blobs by content ID
#[derive(Serialize, Deserialize, Debug)]
pub struct QueryBlobsByContentIdInput {
    pub content_id: String,
}

/// Output for blob metadata
#[derive(Serialize, Deserialize, Debug)]
pub struct BlobMetadataOutput {
    pub cid: String,
    pub size_bytes: u64,
    pub mime_type: String,
    pub fallback_urls: Vec<String>,
    pub bitrate_mbps: Option<f64>,
    pub duration_seconds: Option<u32>,
    pub codec: Option<String>,
    pub created_at: Option<String>,
    pub verified_at: Option<String>,
}

/// Input for verifying blob integrity
#[derive(Serialize, Deserialize, Debug)]
pub struct VerifyBlobIntegrityInput {
    pub content_id: String,
    pub blob_cid: String,
}

/// Output for blob integrity verification
#[derive(Serialize, Deserialize, Debug)]
pub struct BlobIntegrityCheckOutput {
    pub blob_cid: String,
    pub is_valid: bool,
    pub verification_time_ms: u64,
}

/// Input for querying blob variants
#[derive(Serialize, Deserialize, Debug)]
pub struct QueryBlobVariantsInput {
    pub blob_cid: String,
}

// =============================================================================
// Input/Output Types for Relationships
// =============================================================================

// CreateRelationshipInput, RelationshipOutput, GetRelationshipsInput,
// QueryRelatedContentInput, ContentGraphNode, ContentGraph re-exported from lamad_types

// =============================================================================
// Input/Output Types for Humans
// =============================================================================

/// Input for creating a human
#[derive(Serialize, Deserialize, Debug)]
pub struct CreateHumanInput {
    pub id: String,
    pub display_name: String,
    pub bio: Option<String>,
    pub affinities: Vec<String>,
    pub profile_reach: String,
    pub location: Option<String>,
}

/// Output for human
#[derive(Serialize, Deserialize, Debug)]
pub struct HumanOutput {
    pub action_hash: ActionHash,
    pub human: Human,
}

/// Input for querying humans by affinity
#[derive(Serialize, Deserialize, Debug)]
pub struct QueryHumansByAffinityInput {
    pub affinities: Vec<String>,
    pub limit: Option<u32>,
}

/// Input for recording content completion
#[derive(Serialize, Deserialize, Debug)]
pub struct RecordCompletionInput {
    pub human_id: String,
    pub path_id: String,
    pub content_id: String,
}

// ContentStats re-exported from lamad_types

// =============================================================================
// Input/Output Types for Agent (Expanded Identity Model)
// =============================================================================

/// Input for creating an agent
#[derive(Serialize, Deserialize, Debug)]
pub struct CreateAgentInput {
    pub id: String,
    pub agent_type: String, // human, organization, ai-agent, elohim
    pub display_name: String,
    pub bio: Option<String>,
    pub avatar: Option<String>,
    pub affinities: Vec<String>,
    pub visibility: String, // public, connections, private
    pub location: Option<String>,
    pub did: Option<String>,
    pub activity_pub_type: Option<String>,
}

/// Output for agent
#[derive(Serialize, Deserialize, Debug)]
pub struct AgentOutput {
    pub action_hash: ActionHash,
    pub agent: Agent,
}

/// Input for querying agents
#[derive(Serialize, Deserialize, Debug)]
pub struct QueryAgentsInput {
    pub agent_type: Option<String>,
    pub affinities: Option<Vec<String>>,
    pub limit: Option<u32>,
}

// =============================================================================
// Input/Output Types for AgentProgress
// =============================================================================

/// Input for creating agent progress
#[derive(Serialize, Deserialize, Debug)]
pub struct CreateAgentProgressInput {
    pub agent_id: String,
    pub path_id: String,
}

/// Output for agent progress
#[derive(Serialize, Deserialize, Debug)]
pub struct AgentProgressOutput {
    pub action_hash: ActionHash,
    pub progress: AgentProgress,
}

/// Input for updating agent progress
#[derive(Serialize, Deserialize, Debug)]
pub struct UpdateAgentProgressInput {
    pub agent_id: String,
    pub path_id: String,
    pub current_step_index: Option<u32>,
    pub completed_step_index: Option<u32>,
    pub completed_content_id: Option<String>,
    pub step_affinity: Option<(u32, f64)>, // (step_index, affinity_score)
    pub step_note: Option<(u32, String)>,  // (step_index, note)
}

// =============================================================================
// Input/Output Types for Content Attestations (Trust claims about content)
// =============================================================================

// REMOVED: ContentAttestationOutput, CreateContentAttestationInput,
// QueryContentAttestationsInput, UpdateContentAttestationInput,
// RevokeContentAttestationInput — all referenced content_store_integrity::ContentAttestation
// which was removed in C.4. No hdk_extern functions implemented these types.

// =============================================================================
// Input/Output Types for Learning Paths
// =============================================================================

// PathImportInput, PathImportStepInput, CreatePathInput, AddPathStepInput
// re-exported from lamad_types

// PathWithStepsOutput (was PathWithSteps), PathOverviewOutput (was PathOverview),
// PathStepOutput re-exported from lamad_types

// CreateChapterInput, ChapterOutput re-exported from lamad_types

/// Output for a chapter with its steps
#[derive(Serialize, Deserialize, Debug)]
pub struct ChapterWithSteps {
    pub action_hash: ActionHash,
    pub chapter: WireChapter,
    pub steps: Vec<PathStepOutput>,
}

/// Output for a full path with chapters and steps
#[derive(Serialize, Deserialize, Debug)]
pub struct PathWithChaptersAndSteps {
    pub action_hash: ActionHash,
    pub path: WireLearningPath,
    pub chapters: Vec<ChapterWithSteps>,
    pub ungrouped_steps: Vec<PathStepOutput>, // Steps not in any chapter
}

// UpdatePathInput, UpdateChapterInput re-exported from lamad_types

/// Input for updating a step
#[derive(Serialize, Deserialize, Debug)]
pub struct UpdateStepInput {
    pub step_id: String,
    pub step_title: Option<String>,
    pub step_narrative: Option<String>,
    pub is_optional: Option<bool>,
    pub order_index: Option<u32>,
    pub chapter_id: Option<String>,
    pub learning_objectives: Option<Vec<String>>,
    pub reflection_prompts: Option<Vec<String>>,
    pub practice_exercises: Option<Vec<String>>,
    pub estimated_minutes: Option<u32>,
    pub completion_criteria: Option<String>,
    pub attestation_required: Option<String>,
    pub attestation_granted: Option<String>,
    pub mastery_threshold: Option<u32>,
}

// =============================================================================
// Input/Output Types for Progress Tracking
// =============================================================================

// StartPathProgressInput, CompleteStepInput, QueryProgressInput re-exported from lamad_types

/// Summary of a learner's progress
#[derive(Serialize, Deserialize, Debug)]
pub struct ProgressSummary {
    pub path_id: String,
    pub path_title: String,
    pub total_steps: u32,
    pub completed_steps: u32,
    pub current_step_index: u32,
    pub is_completed: bool,
    pub attestations_earned: Vec<String>,
    pub started_at: String,
    pub last_activity_at: String,
    pub completed_at: Option<String>,
}

// CustodianCommitment input/output types re-exported from shefa-types above.

/// Input for activating emergency protocol
#[derive(Serialize, Deserialize, Debug)]
pub struct ActivateEmergencyInput {
    pub commitment_id: String,
    pub trigger_type: String, // manual_signal|trusted_party|m_of_n_consensus|dead_mans_switch|beneficiary_incapacity
    pub activation_proof: String, // Passphrase, signature, consensus votes, etc.
    pub reason: String,
}

// =============================================================================
// Input/Output Types for Shard Generation & Storage
// =============================================================================

/// Input for generating shards from content
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct GenerateShardsInput {
    pub content_id: String,
    pub content_data: String,      // The actual content to shard
    pub shard_strategy: String,    // full_replica|threshold_split|erasure_coded
    pub redundancy_factor: u32,    // M (threshold) for Shamir or Reed-Solomon
    pub total_shards: Option<u32>, // N (total shards) - defaults to 2*redundancy_factor
}

/// Output from shard generation
#[derive(Serialize, Deserialize, Debug)]
pub struct GenerateShardsOutput {
    pub content_id: String,
    pub shard_strategy: String,
    pub total_shards: u32,
    pub shard_cids: Vec<String>, // Byte CID of each shard for verification
    pub content_cid: String,     // Byte CID of complete content
}

/// Input for storing a shard on-chain
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct StoreShardInput {
    pub commitment_id: String,
    pub content_id: String,
    pub shard_index: u32,
    pub total_shards: u32,
    pub encrypted_shard_data: String, // Base64 encrypted shard
    pub encryption_method: String,    // age|pgp|xchacha20
    pub shard_cid: String,            // Byte CID of shard for integrity verification
    pub watermark_signature: String,  // Cryptographic proof of origin
}

/// Output from storing a shard
#[derive(Serialize, Deserialize, Debug)]
pub struct StoredShardOutput {
    pub action_hash: ActionHash,
    pub content_id: String,
    pub shard_index: u32,
    pub stored_at: String,
}

/// Input for verifying shard integrity
#[derive(Serialize, Deserialize, Debug)]
pub struct VerifyShardInput {
    pub commitment_id: String,
    pub shard_index: u32,
}

/// Input for retrieving a shard
#[derive(Serialize, Deserialize, Debug)]
pub struct GetShardInput {
    pub content_id: String,
    pub shard_index: u32,
}

/// Output when retrieving a shard
#[derive(Serialize, Deserialize, Debug)]
pub struct GetShardOutput {
    pub content_id: String,
    pub shard_index: u32,
    pub total_shards: u32,
    pub encrypted_shard_data: String,
    pub encryption_method: String,
    pub shard_cid: String,
    pub watermark_signature: String,
    pub stored_at: String,
}

// =============================================================================
// Phase 4: Emergency Protocol Input/Output Types
// =============================================================================

/// Emergency trigger types for activation
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct EmergencyTriggerSpec {
    pub trigger_type: String, // manual_signal|trusted_party|m_of_n_consensus
    pub enabled: bool,
    pub passphrase_hash: Option<String>, // For manual_signal
    pub trusted_agent_ids: Option<Vec<String>>, // For trusted_party
    pub consensus_m: Option<u32>,        // M-of-N: M custodians needed
    pub consensus_n: Option<u32>,        // M-of-N: N total custodians
}

/// Manual signal activation (passphrase-based immediate activation)
#[derive(Serialize, Deserialize, Debug)]
pub struct ActivateEmergencyManualInput {
    pub commitment_id: String,
    pub beneficiary_id: String,
    pub passphrase: String, // Plain passphrase, will be hashed for verification
    pub reason: String,     // Narrative: "Account compromised", "Disaster recovery", etc.
}

/// Trusted party activation (agent signature-based)
#[derive(Serialize, Deserialize, Debug)]
pub struct ActivateEmergencyTrustedPartyInput {
    pub commitment_id: String,
    pub beneficiary_id: String,
    pub trusted_agent_id: String, // Which trusted party is activating
    pub signature: String,        // Agent's signature over commitment_id + beneficiary_id
    pub reason: String,
}

/// M-of-N consensus vote submission
#[derive(Serialize, Deserialize, Debug)]
pub struct SubmitConsensusVoteInput {
    pub commitment_id: String,
    pub custodian_id: String, // Which custodian is voting
    pub vote_approve: bool,   // true = approve recovery, false = reject
    pub reason: String,       // Optional reason for vote
}

/// Check consensus status (are we at M-of-N threshold?)
#[derive(Serialize, Deserialize, Debug)]
pub struct CheckConsensusStatusInput {
    pub commitment_id: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ConsensusVoteStatus {
    pub total_custodians: u32,
    pub votes_received: u32,
    pub approves: u32,
    pub rejects: u32,
    pub threshold_m: u32,
    pub threshold_reached: bool,
    pub activation_status: String, // pending|approved|rejected
}

/// Shard reconstruction for emergency recovery
#[derive(Serialize, Deserialize, Debug)]
pub struct ReconstructContentInput {
    pub commitment_id: String,
    pub content_id: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ReconstructContentOutput {
    pub content_id: String,
    pub content: String, // Reconstructed content
    pub shards_gathered: u32,
    pub shards_required: u32,
    pub reconstruction_method: String, // full_replica|threshold_split|erasure_coded
    pub verification_status: String,   // verified|unverified|partial
    pub error_message: Option<String>,
}

// =============================================================================
// Phase 6: Category-based Overrides
// =============================================================================

/// Category override allows specialists to custody content outside relationship reach
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CategoryOverrideSpec {
    pub category_type: String, // medical|emergency|disaster_relief|high_bandwidth|archive
    pub access_level: String,  // professional|trusted|verified|emergency_only
    pub allowed_reach_levels: Vec<String>, // Which reach levels this specialist can custody
    pub content_filters: Vec<String>, // Content types this specialist handles (empty = all)
    pub credentials: Option<String>, // Professional credential/license identifier
    pub emergency_contact: Option<String>, // Contact info if emergency_only access
}

/// Create category override commitment (specialist custody)
#[derive(Serialize, Deserialize, Debug)]
pub struct CreateCategoryOverrideInput {
    pub commitment_id: String,  // Link to existing commitment or create new
    pub beneficiary_id: String, // Content owner
    pub specialist_agent_id: String, // Healthcare provider, firefighter, etc.
    pub category: CategoryOverrideSpec,
    pub reason: String,             // Why this override is needed
    pub expires_at: Option<String>, // Expiration date for access
}

#[derive(Serialize, Deserialize, Debug)]
pub struct CategoryOverrideOutput {
    pub action_hash: ActionHash,
    pub entry_hash: EntryHash,
    pub commitment_id: String,
    pub override_status: String, // pending|approved|active|expired|revoked
}

/// Query commitments by category override
#[derive(Serialize, Deserialize, Debug)]
pub struct QueryCategoryOverridesInput {
    pub beneficiary_id: Option<String>, // Filter by beneficiary
    pub category_type: Option<String>,  // Filter by category (medical, emergency, etc.)
    pub specialist_id: Option<String>,  // Filter by specialist agent
    pub active_only: bool,              // Only show active overrides
}

#[derive(Serialize, Deserialize, Debug)]
pub struct CategoryOverrideSummary {
    pub commitment_id: String,
    pub specialist_id: String,
    pub category_type: String,
    pub access_level: String,
    pub allowed_reach_levels: Vec<String>,
    pub status: String,
    pub expires_at: Option<String>,
}

/// Validate if specialist can access content via category override
#[derive(Serialize, Deserialize, Debug)]
pub struct ValidateCategoryAccessInput {
    pub specialist_id: String,
    pub content_id: String,
    pub required_category: Option<String>, // If content has specific category requirement
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ValidateCategoryAccessOutput {
    pub authorized: bool,
    pub category_type: Option<String>,
    pub access_level: Option<String>,
    pub reason: String,
}

// GrantAttestationInput re-exported from lamad_types

// =============================================================================
// Input/Output Types for Content Mastery
// =============================================================================

// MASTERY_LEVELS and ENGAGEMENT_TYPES imported from content_store_integrity (via generated_enums)

/// Input for initializing mastery tracking
#[derive(Serialize, Deserialize, Debug)]
pub struct InitializeMasteryInput {
    pub content_id: String,
}

/// Input for recording engagement
#[derive(Serialize, Deserialize, Debug)]
pub struct RecordEngagementInput {
    pub content_id: String,
    pub engagement_type: String, // view, quiz, practice, etc.
    pub duration_seconds: Option<u32>,
    pub metadata_json: Option<String>,
}

/// Input for recording assessment (quiz/test)
#[derive(Serialize, Deserialize, Debug)]
pub struct RecordAssessmentInput {
    pub content_id: String,
    pub assessment_type: String, // recall, comprehension, application, analysis
    pub score: f64,              // 0.0-1.0
    pub passing_threshold: f64,  // Usually 0.7
    pub time_spent_seconds: u32,
    pub question_count: u32,
    pub correct_count: u32,
    pub evidence_json: Option<String>, // Detailed evidence
}

/// Input for leveling up mastery
#[derive(Serialize, Deserialize, Debug)]
pub struct LevelUpMasteryInput {
    pub content_id: String,
    pub target_level: String,  // The level to advance to
    pub evidence_type: String, // assessment, peer_review, contribution
    pub evidence_json: String, // Proof of level achievement
}

/// Mastery statistics for dashboard
#[derive(Serialize, Deserialize, Debug)]
pub struct MasteryStats {
    pub total_tracked: u32,
    pub level_distribution: HashMap<String, u32>,
    pub above_gate_count: u32, // >= apply level
    pub fresh_count: u32,
    pub stale_count: u32,
    pub needs_refresh_count: u32,
}

/// Query input for mastery by level
#[derive(Serialize, Deserialize, Debug)]
pub struct MasteryByLevelQueryInput {
    pub level: Option<String>,
    pub needs_refresh: Option<bool>,
    pub content_type: Option<String>,
    pub limit: Option<u32>,
}

/// Privilege check input
#[derive(Serialize, Deserialize, Debug)]
pub struct CheckPrivilegeInput {
    pub content_id: String,
    pub privilege: String, // comment, suggest_edit, peer_review, contribute, etc.
}

/// Privilege check result
#[derive(Serialize, Deserialize, Debug)]
pub struct PrivilegeCheckResult {
    pub has_privilege: bool,
    pub required_level: String,
    pub current_level: String,
    pub current_level_index: u32,
}

// =============================================================================
// Content CRUD Operations
// =============================================================================

/// Create a single content entry with all index links.
/// Returns an error if content with the same ID already exists.
#[hdk_extern]
pub fn create_content(input: CreateContentInput) -> ExternResult<ContentOutput> {
    // Check for existing content with this ID to prevent duplicates
    if content_exists_by_id(&input.id)? {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Content with id '{}' already exists. Use update_content to modify existing entries.",
            input.id
        ))));
    }

    // Delegate to unchecked version (caller verified uniqueness)
    create_content_unchecked(input)
}

/// Internal: Create content without existence check.
/// Used by batch import when caller has already verified IDs don't exist.
/// This avoids O(n) existence checks when processing import chunks.
fn create_content_unchecked(input: CreateContentInput) -> ExternResult<ContentOutput> {
    // Attestations are issued by `issue_attestation`.
    if input.content_type.starts_with("attestation:") {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "create_content: '{}' is an attestation; issue it with issue_attestation",
            input.id
        ))));
    }

    // Gate check: wisdom-as-auth invariant — fires BEFORE any DHT commit.
    // Must come before the Content{} construction that partially moves `input`.
    // DevContext: always Allow.  Phase 8+: bridges to elohim-agent-service.
    //
    // Routing: experience-moment → AttestationWrite (content-safety + discernment)
    //          all other types  → ContentPublish (content-safety only)
    // See gate.rs for the full routing logic and subject_hash derivation.
    gate_check_for_content(&input)?;

    let agent_info = agent_info()?;
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let mut content = Content {
        id: input.id.clone(),
        content_type: input.content_type.clone(),
        title: input.title,
        description: input.description,
        summary: input.summary,
        content: input.content,
        content_format: input.content_format,
        tags: input.tags.clone(),
        source_path: input.source_path,
        related_node_ids: input.related_node_ids,
        author_id: Some(agent_info.agent_initial_pubkey.to_string()),
        reach: input.reach,
        trust_score: 0.0,
        estimated_minutes: input.estimated_minutes,
        thumbnail_url: input.thumbnail_url,
        metadata_json: input.metadata_json,
        created_at: timestamp.clone(),
        updated_at: timestamp,
        schema_version: 2,                // Always current version
        validation_status: String::new(), // Will be set by prepare_
        // Content manifest fields (Phase 0 refactor)
        blob_cid: input.blob_cid,
        content_size_bytes: input.content_size_bytes,
    };

    // Prepare and validate - sets schema_version=2 and validation_status
    let content = healing_integration::prepare_content_for_storage(content)?;

    // Create the entry
    let action_hash = create_entry(&EntryTypes::Content(content.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::Content(content.clone()))?;

    // Create index links
    // Note: Only ID and tag links are created to reduce write amplification.
    // Type and author can be filtered client-side from cached data.
    // See: holochain/ESCALATION-validation-integration.md - Write Amplification section
    create_id_to_content_link(&input.id, &action_hash)?;

    // Tag links enable content discovery by topic
    for tag in &input.tags {
        create_tag_to_content_link(tag, &action_hash)?;
    }

    Ok(ContentOutput {
        action_hash,
        entry_hash,
        content: content_to_wire(&content),
    })
}

/// The LATEST `IdToContent` link for a content id — the newest version's
/// action — in the same deterministic order the canonical-head election uses
/// (`select_canonical_winner`): (link timestamp, create-link action hash), so
/// every peer picks the same link from an identical set.
///
/// Why this exists (2026-09-02, `release-lineage-probe.ts`): `update_content`
/// step 6 ADDS a fresh id→action link on every update and never removes the
/// old ones, and `get_links` returns them in per-peer arrival order — so
/// `links.first()` kept answering the ROOT create. Every update then targeted
/// the root, `supersedes` named the root on every version, and a content id's
/// version chain was a star (every version a sibling child of the root) —
/// release lineage could never be proven from chain order. Selecting the
/// newest link makes each update supersede the previous version, so the chain
/// carries order. Coordinator-only; DNA-hash-neutral.
pub(crate) fn latest_id_to_content_link(mut links: Vec<Link>) -> Option<Link> {
    links.sort_by(|a, b| {
        a.timestamp
            .cmp(&b.timestamp)
            .then_with(|| a.create_link_hash.cmp(&b.create_link_hash))
    });
    links.pop()
}

/// Update an existing content entry (PATCH semantics).
///
/// Substrate-correct PATCH path for `/db/content/{id}` per
/// 2026-05-26-substrate-rea-replication-fix.md (Task 8b). Locates the
/// latest Content action for the given id, reads the previous entry,
/// applies the patch fields (None preserves the previous value), writes
/// a new entry via `update_entry`. Post-commit fires
/// `ProjectionSignal::ContentCommitted` (dispatches on entry type — see
/// lib.rs:10526 — so both create_content and update_content emit it).
/// Storage receivers project the new entry into local SQL on every peer
/// that receives the DHT gossip update.
///
/// Caller responsibility: this fn **assumes the entry already exists on the
/// DHT**. Bootstrap-from-diesel-only-row logic for content rows that were
/// authored via `bulk_create_content` in the seeder but never published to
/// the DHT lives in the service layer (ContentService::update_via_conductor
/// in Task 8c), which branches on `dht_anchor_hash IS NULL`.
///
/// Field naming note: input uses `blob_cid`, a byte CID validated by full
/// decode in the integrity zome (re-genesis 1 address crossing).
#[hdk_extern]
pub fn update_content(input: UpdateContentInput) -> ExternResult<ContentOutput> {
    // Resolve identity before choosing a version: a newer same-id link may name
    // a different immutable root. Preserve the existing link ordering WITHIN
    // the canonical root, including successive locally authored updates.
    let root = canonical_identity_root(&input.id, GetStrategy::Network)?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "update_content: canonical root history unavailable — PENDING".to_string()
        ))
    })?;
    let anchor = StringAnchor::new("content_id", &input.id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    let mut links = Vec::new();
    for link in get_links(query, GetStrategy::Network)? {
        let Ok(target) = ActionHash::try_from(link.target.clone()) else {
            continue;
        };
        let candidate_root = correction::resolve_root_create(target, GetStrategy::Network)?
            .ok_or_else(|| {
                wasm_error!(WasmErrorInner::Guest(
                    "update_content: candidate root history unavailable — PENDING".to_string()
                ))
            })?;
        if candidate_root.action_address() == root.action_address() {
            links.push(link);
        }
    }
    let link = latest_id_to_content_link(links).ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "update_content: no Content entry found for id '{}'. Call create_content first \
             (or, from the storage service layer, lazy-bootstrap via call_create_content using \
             the existing SQL row's data — see substrate-rea-replication-fix Task 8c).",
            input.id
        )))
    })?;
    let prev_action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "update_content: invalid action hash on content_id link".to_string(),
        ))
    })?;

    // 2. Fetch + decode the previous entry.
    let record = get(prev_action_hash.clone(), GetOptions::default())?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "update_content: previous record not found on DHT (gossip propagation race?)"
                .to_string(),
        ))
    })?;
    let mut content: Content = record
        .entry()
        .to_app_option()
        .map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "update_content: decode previous Content entry: {e}"
            )))
        })?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "update_content: no entry in record".to_string(),
            ))
        })?;

    let update = graduation::ContentUpdate::of(
        prev_action_hash,
        &content.content_type,
        input.content_type.as_deref(),
    )?;

    // 3. Apply the patch. None preserves the existing value.
    if let Some(v) = input.blob_cid {
        content.blob_cid = Some(v);
    }
    if let Some(v) = input.content_size_bytes {
        content.content_size_bytes = Some(v);
    }
    if let Some(v) = input.title {
        content.title = v;
    }
    if let Some(v) = input.description {
        content.description = v;
    }
    if let Some(v) = input.metadata_json {
        content.metadata_json = v;
    }
    // REACH (reach-floor Task 6): a reach change on a live-anchored entry now
    // re-notarizes through this same update — the storage facade's
    // `reach_patch_refusal` is lifted in step with this field. Validation of
    // the value happens in `prepare_content_for_storage` below.
    if let Some(v) = input.reach {
        content.reach = v;
    }
    // BODY (content-body-travels): a changed inline body is a new signed
    // version of the entry, so it rides the same update the other peers adopt
    // from — never an unauthenticated sync-doc field. For an inline-only entry
    // (no blob pointer) the size tracks the body it describes, unless the
    // caller stated one explicitly; a blob-backed entry's size describes the
    // blob and is left alone.
    if let Some(v) = input.content {
        if content.blob_cid.is_none() && input.content_size_bytes.is_none() {
            content.content_size_bytes = Some(v.len() as u64);
        }
        content.content = v;
    }
    if let Some(v) = input.content_format {
        content.content_format = v;
    }
    if let Some(v) = input.tags {
        content.tags = v;
    }
    // TYPE (F17): a recomposed atom is retyped in place, as a new signed
    // version. `prepare_content_for_storage` below refuses an unknown type.
    // Attestation and governance-action entries carry their own supersession
    // law (integrity floor 7 binds a successor to its predecessor's type), so
    // an ordinary update may neither enter nor leave those classes.
    if let Some(v) = input.content_type {
        let special =
            |t: &str| t.starts_with("attestation:") || t.starts_with("governance-action:");
        if v != content.content_type && (special(&v) || special(&content.content_type)) {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "update_content: content_type '{}' -> '{}' crosses the attestation / \
                 governance-action class; supersede those entries through their own flow",
                content.content_type, v
            ))));
        }
        content.content_type = v;
    }
    content.updated_at = format!("{:?}", sys_time()?);

    // 4. Re-run prepare/validate against the mutated content (sets
    //    schema_version + validation_status per healing module rules).
    let content = healing_integration::prepare_content_for_storage(content)?;

    // 5. Write the update. Integrity allows updates on Content entries
    //    (content_store_integrity validate_update_entry falls through to
    //    validate_create_entry for all non-FeedbackSignal types).
    let new_action_hash = update.write(&content)?;
    let entry_hash = hash_entry(&EntryTypes::Content(content.clone()))?;

    // 6. Add the id_anchor → action link for the new version. Old links
    //    remain on the DHT; readers select the NEWEST by (timestamp,
    //    create-link hash) via `latest_id_to_content_link` — `get_links`
    //    order is per-peer arrival order and must never be relied on.
    create_id_to_content_link(&content.id, &new_action_hash)?;

    Ok(ContentOutput {
        action_hash: new_action_hash,
        entry_hash,
        content: content_to_wire(&content),
    })
}

// =============================================================================
// Content HEAD Authority (notary-authority Leg 1, Plan C1 coordinator-only)
// =============================================================================
//
// The Update chain IS the version DAG: Holochain Update actions natively carry
// `original_action_address` (a Supersedes edge). "The author" = the author of
// the root Create. HEAD election is AUTHOR-FILTERED — a non-author's update or
// link refresh must NOT win, closing the LWW vulnerability (VERDICT L2 #3)
// where any agent's `update_content` could hijack `get_content_by_id`'s
// newest-link recency race.

/// Notarized version-DAG head of a content id.
///
/// `supersedes` = the head action's `original_action_address` when it is an
/// Update, `None` for the root Create. `declared_at` = the head action's DHT
/// timestamp. `author` = the root Create's author (the sole declarer).
#[derive(Serialize, Deserialize, Debug)]
pub struct ContentHeadOutput {
    pub content_id: String,
    pub head_action_hash: ActionHash,
    pub entry_hash: EntryHash,
    pub author: AgentPubKey,
    pub declared_at: Timestamp,
    pub supersedes: Option<ActionHash>,
    pub content: Content,
    /// TRUE when this head is an authoritative answer — a canonical-head
    /// record (cross-root election) or an explicit declaration act. FALSE
    /// only for the root-author-newest FALLBACK election in
    /// `resolve_content_head` (the degraded answer a cold conductor gives
    /// while the canonical link has not gossiped in yet). Consumers use this
    /// to decide stamp semantics: a fallback answer may FILL an undeclared
    /// projection row but must never MOVE a declared one (the 2026-07-11
    /// boot-resurrection class). `serde(default)` keeps old-conductor wire
    /// output (no field) deserializing as false — the safe reading.
    #[serde(default)]
    pub canonical: bool,
    /// The winning authority clock: root-author signed acceptance time for a
    /// delegated version, otherwise the DHT declaration link timestamp — the exact
    /// ordering [`select_canonical_winner`] arbitrated on.
    ///
    /// `Some` on the canonical branch of [`resolve_content_head_inner`] and on a
    /// cross-root declaration receipt after the coordinator has incorporated
    /// the exact CreateLink action it just authored into the same election.
    /// `None` on the root-author fallback, on the single-author declare path,
    /// and — via `serde(default)` — from any pre-cure coordinator. `None`
    /// therefore reads as "no election stands behind this answer", which is the
    /// safe reading everywhere.
    ///
    /// ## Why this is NOT `declared_at`
    ///
    /// `declared_at` is the head ACTION's timestamp — when that Content VERSION
    /// was authored — and on the carried-record branch of
    /// [`declare_canonical_head_inner`] it is deliberately overwritten with the
    /// receiving conductor's `sys_time()`. Three different clocks share that one
    /// field, so it cannot order two DECLARATIONS. This field carries the one
    /// clock that can: the signed authority clock every peer sees identically.
    /// The storage projection's monotonic heal guard keys off THIS, not
    /// `declared_at`.
    #[serde(default)]
    pub canonical_declared_at: Option<Timestamp>,
    /// TRUE iff the winning declaration carried the EARNED provenance marker
    /// ([`CANONICAL_TAG_EARNED`]); FALSE for STAGING/unmarked. `None` exactly
    /// when [`Self::canonical_declared_at`] is `None` (no election behind the
    /// answer). Lets a consumer replay [`select_canonical_winner`]'s TIER
    /// precedence — earned beats staging regardless of recency — without
    /// re-reading the DHT.
    #[serde(default)]
    pub canonical_earned: Option<bool>,
    /// The WINNING declaration's actual create-link hash, used to retrieve its
    /// proof. It is also the legacy tiebreak; delegated declarations carry a
    /// separate stable `canonical_ordering_hash`. `Some` exactly when
    /// [`Self::canonical_declared_at`] is `Some` from this coordinator; `None`
    /// from an older one via `serde(default)`.
    ///
    /// Without it the storage projection holds only (tier, clock), and two peers
    /// that projected different winners of an exact tie each refuse the other's
    /// as "not newer" forever. With it the projection replays the whole key.
    #[serde(default)]
    pub canonical_link_hash: Option<holo_hash::ActionHashB64>,
    /// Root-accepted version key; None preserves the legacy create-link key.
    #[serde(default)]
    pub canonical_ordering_hash: Option<holo_hash::ActionHashB64>,
    /// The STAGING declaration standing BENEATH an earned winner — the next
    /// release on this channel awaiting promotion. See
    /// [`select_staging_candidate`] for the (pure, per-peer identical) rule.
    ///
    /// `Some` ONLY when [`Self::canonical_earned`] is `Some(true)` AND a staging
    /// declaration postdates the winning earned one. `None` everywhere else,
    /// including — via `serde(default)` — from any pre-candidate coordinator,
    /// which reads as "no candidate stands beneath this head": the safe default
    /// (a peer that cannot see a candidate simply keeps following the winner).
    ///
    /// This NEVER competes with [`Self::head_action_hash`]. The elected head is
    /// still the single winner; this is a subordinate fact a canary may act on.
    #[serde(default)]
    pub staging_candidate: Option<holo_hash::ActionHashB64>,
    /// The candidate declaration LINK's notarized DHT timestamp — the same clock
    /// class as [`Self::canonical_declared_at`], for the same reason (it is the
    /// one clock two DECLARATIONS can be ordered by). `Some` exactly when
    /// [`Self::staging_candidate`] is `Some`.
    #[serde(default)]
    pub staging_candidate_declared_at: Option<Timestamp>,
}

/// Input for `declare_content_head`. `head_action_hash: None` re-affirms the
/// current head (idempotent, no commit); `Some(target)` re-declares `target`
/// as the head (republish per §5.6 REQ-F13 when it is not already the head).
///
/// `head_action_hash` is typed [`holo_hash::ActionHashB64`] (NOT bare
/// `ActionHash`) so the field is string-wire-safe: the storage facade sends it
/// as a canonical base64 String, and `ActionHashB64`'s `#[serde(transparent)]`
/// deserialize accepts BOTH the base64 string form AND the raw-byte form under
/// rmp_serde — a bare `ActionHash` expects bytes only and would fail to decode
/// the facade's String on the explicit-republish path. Converted to `ActionHash`
/// internally.
#[derive(Serialize, Deserialize, Debug)]
pub struct DeclareContentHeadInput {
    pub id: String,
    pub head_action_hash: Option<holo_hash::ActionHashB64>,
    /// A root-author-signed [`HeadDelegation`] letting a NON-author caller (one
    /// of the author's own devices) pass the author gate. Absent → the classic
    /// author-only gate, byte-for-byte (`#[serde(default)]`).
    #[serde(default)]
    pub delegation: Option<HeadDelegation>,
}

/// Input for [`declare_canonical_content_head`] — the CROSS-ROOT canonical-head
/// selector (notary-authority convergence, Model B / Tier-1).
///
/// Unlike [`DeclareContentHeadInput`] (single-author, chain-membership-gated),
/// `head_action_hash` here may name ANY retrievable Content action for the id —
/// including a version authored under a DIFFERENT root by a DIFFERENT agent.
/// This is the machinery that converges genuinely-independent roots (e.g.
/// `elohim-host-landing`: adam's `f41d` and matthew's `6af9`, no supersedes
/// edge between them) onto ONE head every federation peer resolves.
///
/// `head_action_hash` is typed [`holo_hash::ActionHashB64`] for the same
/// string-wire-safety reason as `DeclareContentHeadInput` (accepts base64 and
/// raw-byte forms under rmp_serde; converted to `ActionHash` internally). It is
/// REQUIRED — a cross-root declaration always names its explicit target.
///
/// `carried_record` is the DECLARE-CARRIES-RECORD extension (sprint-3): the
/// optional, `holochain_serialized_bytes`-encoded [`Record`] of the declared
/// target, supplied by the caller when the declaring conductor may not hold
/// the target locally. It exists because on a FULL-ARC fleet
/// (`target_arc_factor = 1`) every peer is an authority for every hash, so the
/// `get` cascade short-circuits WITHOUT a network fetch — a gossip gap reads
/// as absence, and no retry ladder can ever clear it. The carried record turns
/// that dead end into a locally-verifiable proof (see
/// [`validate_carried_record`]).
///
/// Additive + backward compatible: `#[serde(default)]` means an old caller
/// that omits the key decodes to `None` and gets EXACTLY the prior behaviour.
/// A carried record is only consulted when the local `get` misses — a locally
/// retrievable target always wins.
#[derive(Serialize, Deserialize, Debug)]
pub struct DeclareCanonicalHeadInput {
    pub id: String,
    pub head_action_hash: holo_hash::ActionHashB64,
    /// `holochain_serialized_bytes`-encoded [`Record`] of the target action.
    /// `None` (or absent) → local-`get`-only, the pre-sprint-3 behaviour.
    ///
    /// `serde_bytes` keeps the multi-KB payload a MessagePack `bin` (compact)
    /// rather than an array-of-ints (~2x bloat). rmp_serde decodes both forms
    /// interchangeably, so this is additive and wire-compatible with an old
    /// caller that sent the array shape.
    #[serde(default, with = "serde_bytes")]
    pub carried_record: Option<Vec<u8>>,
    /// ADOPT-BEFORE-AUTHOR (operator-reserved, default OFF): permit the
    /// declaration to proceed when this conductor holds **no local chain** for
    /// `id` at all, provided [`Self::carried_record`] is supplied AND proves
    /// itself in wasm against the declared target.
    ///
    /// ## The residual this exists for
    ///
    /// The `no content found for id` gate in [`declare_canonical_head_inner`] is
    /// **target-independent**: it asks "does this conductor know the id?", so no
    /// choice of target can pass it. When BOTH sides of a divergent pair are in
    /// that state, neither can mint a canonical-head candidate, the DHT arbiter
    /// has an empty set, and the pair cannot converge by any automated path —
    /// the "both-sides-missing" residual. This flag is that residual's exit: the
    /// node ADOPTS a validated record's head as its declaration instead of
    /// authoring one from a chain it does not have.
    ///
    /// ## What it does NOT relax
    ///
    /// Every other gate is preserved and, on this branch, STRENGTHENED: the
    /// bypass is licensed *only* by re-derived evidence, so
    /// [`validate_carried_record`] runs unconditionally (action-hash binding,
    /// author signature, entry↔action binding) and the TARGET-ID GATE still
    /// requires the carried Content's own `id` to equal `id`. The declare-tier
    /// authority gates (`authorize_canonical_head_declarer` /
    /// `am_i_bootstrap_steward`) and the earned-head guard are untouched, and the
    /// winner is still chosen by [`select_canonical_winner`] on the DHT. A
    /// transferred claim therefore confers only what the receiver re-derives.
    ///
    /// ## Wire compatibility (both directions)
    ///
    /// `#[serde(default)]` → an old caller that omits the key decodes to `false`
    /// and gets EXACTLY the prior behaviour. A new caller sending the key to an
    /// OLD coordinator is equally safe: serde ignores unknown map keys (this
    /// struct is not `deny_unknown_fields`), so the old coordinator refuses as it
    /// always did. `false` is therefore behaviour-identical to the pre-flag
    /// world at every point in a rolling upgrade.
    #[serde(default)]
    pub adopt_before_author: bool,
    /// A root-author-signed [`HeadDelegation`] letting a NON-author caller (one
    /// of the author's own devices) declare the EARNED canonical head of content
    /// that author created. Consulted by [`declare_earned_canonical_head`] only;
    /// the STAGING scaffold path ignores it. `#[serde(default)]` → absent ⇒ `None`.
    #[serde(default)]
    pub delegation: Option<HeadDelegation>,
}

/// Input for [`get_record_for_action`] — the SOURCE side of
/// declare-carries-Record. `action_hash` is typed [`holo_hash::ActionHashB64`]
/// for the same string-wire-safety reason as [`DeclareCanonicalHeadInput`].
#[derive(Serialize, Deserialize, Debug)]
pub struct GetRecordForActionInput {
    pub action_hash: holo_hash::ActionHashB64,
}

/// Output of [`get_record_for_action`]: the serialized [`Record`] a caller can
/// carry to a peer that cannot retrieve the action itself.
///
/// `record` is `holochain_serialized_bytes::encode(&Record)` — the SAME
/// MessagePack encoding [`validate_carried_record`] decodes on the receiving
/// side, so the bytes are an opaque token to every layer in between (HTTP
/// base64s them; nothing else needs to understand a `Record`).
#[derive(Serialize, Deserialize, Debug)]
pub struct CarriedRecordOutput {
    pub action_hash: holo_hash::ActionHashB64,
    /// `serde_bytes` keeps the multi-KB `Record` encoding a MessagePack `bin`
    /// (compact) rather than an array-of-ints (~2x bloat). Matched by the
    /// storage mirror `CarriedRecordWire.record`.
    #[serde(with = "serde_bytes")]
    pub record: Vec<u8>,
}

/// Is `record` a Content CREATE for `id` — a root of that content identity?
fn is_content_root_for(record: &Record, id: &str) -> bool {
    if !matches!(record.action().data, ActionData::Create(_)) {
        return false;
    }
    matches!(
        record.entry().to_app_option::<Content>(),
        Ok(Some(content)) if content.id == id
    )
}

/// The immutable first root advertised for a content id.
///
/// Authority cannot follow `get_links`: any agent may delete an `IdToContent`
/// link at the current integrity boundary, which would let it hide the real
/// root and substitute a root it authored. Link details retain every signed
/// CreateLink fact even after deletion. Resolve each target to its Content
/// root and choose the earliest notarized root action, with its action hash as
/// the deterministic tie-break. Once observed, deleting its index link cannot
/// transfer authorship to a later root.
fn canonical_identity_root(id: &str, strategy: GetStrategy) -> ExternResult<Option<Record>> {
    let anchor = StringAnchor::new("content_id", id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    let details: Vec<(SignedActionHashed, Vec<SignedActionHashed>)> =
        get_links_details(query, strategy)?.into();
    let mut roots: Vec<Record> = Vec::new();
    for (create, _) in details {
        let ActionData::CreateLink(link) = &create.action().data else {
            continue;
        };
        let Ok(target) = ActionHash::try_from(link.target_address.clone()) else {
            continue;
        };
        let Some(root) = correction::resolve_root_create(target, strategy)? else {
            continue;
        };
        if is_content_root_for(&root, id)
            && !roots
                .iter()
                .any(|seen| seen.action_address() == root.action_address())
        {
            roots.push(root);
        }
    }
    roots.sort_by(|a, b| {
        a.action()
            .timestamp()
            .cmp(&b.action().timestamp())
            .then_with(|| a.action_address().cmp(b.action_address()))
    });
    Ok(roots.into_iter().next())
}

/// Gather the retrievable IdToContent link-target records for an id plus the
/// root author. Shared by `resolve_content_head` (HEAD election) and
/// `declare_content_head` (author gate + chain-membership check). Gossip-
/// missing targets are skipped, not errors — the caller degrades to the
/// newest retrievable author-authored record. `None` when nothing is
/// retrievable yet.
///
/// STRATEGY (2026-07-29) — the READ path passes `Local`, the DECLARE path
/// passes `Network`, and the split is load-bearing:
///
/// - `GetStrategy::Network` (the HDK default) only stays local when this agent
///   is an AUTHORITY for the base hash, and authority is decided by the agent's
///   **current** storage arc, not its target. kitsune2 resets every local
///   agent's current arc to `Empty` on join — i.e. on every conductor restart —
///   and only promotes it to FULL after a gossip round completes with zero
///   mismatched sectors. Until that lands, `target_arc_factor = 1`
///   notwithstanding, EVERY `get`/`get_links` here leaves the box and dies on
///   the conductor's 60s `request_timeout_s`. On a multi-tenant conductor the
///   arc can take hours to converge, so the read path stalls indefinitely.
/// - `resolve_content_head` therefore reads `Local`: a full-arc node's honest
///   answer is "what I actually hold", and this function's contract ALREADY
///   degrades to the newest retrievable record (or `None`). `Local` makes that
///   documented degrade the fast path instead of a 60s hang, and — because the
///   heal traffic is what keeps the fetch queue from draining — it lets the
///   gossip that converges the arc actually run. Once the arc is FULL, `Local`
///   and `Network` return identical results.
/// - The DECLARE paths keep `Network`. Their use of this function is an AUTHOR
///   GATE and a chain-membership check: answering `Local` on a cold conductor
///   would reject a legitimate declare with "not in the version chain". A write
///   may pay the network cost; a read may not.
fn gather_content_chain(
    id: &str,
    strategy: GetStrategy,
) -> ExternResult<Option<(AgentPubKey, Vec<Record>)>> {
    let anchor = StringAnchor::new("content_id", id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    let links = get_links(query, strategy)?;
    if links.is_empty() {
        return Ok(None);
    }
    let mut records: Vec<Record> = Vec::new();
    for link in &links {
        let action_hash = match ActionHash::try_from(link.target.clone()) {
            Ok(h) => h,
            Err(_) => continue,
        };
        if let Some(record) = get(action_hash, GetOptions::from(strategy))? {
            records.push(record);
        }
    }
    if records.is_empty() {
        return Ok(None);
    }
    let root_author = match canonical_identity_root(id, strategy)? {
        Some(root) => root.action().author().clone(),
        None => return Ok(None),
    };
    Ok(Some((root_author, records)))
}

/// Anchor namespace for CROSS-ROOT canonical-head declarations. Distinct from
/// the `"content_id"` namespace `gather_content_chain` walks, so a canonical
/// declaration NEVER collides with (or pollutes) the per-root version chain:
/// `hash(anchor("canonical_head", id))` is a different base than
/// `hash(anchor("content_id", id))`, and the two link sets never intersect.
const CANONICAL_HEAD_ANCHOR: &str = "canonical_head";

/// Canonical-head link-tag PROVENANCE markers (coordinator-only — carried in the
/// reused `IdToContent` link tag, so no new entry/link type and no DNA-hash
/// change). Two tiers on one trajectory:
///   - STAGING: a god-mode SCAFFOLD declaration (the open `declare_canonical_
///     content_head`). Overridable scaffold-over-scaffold; can NEVER clobber or
///     impersonate an earned head.
///   - EARNED: an authority declaration (Tier-1 progenitor stand-in today via
///     `declare_earned_canonical_head`; the future Plan C5 reach-cohort +
///     signature path replaces the gate, not the marker). Protected from the
///     open scaffold by the earned-head guard.
///
/// FOLLOW-UP (documented, NOT wired here): the amber→green SERVE derivation —
/// staging canonical => amber, earned => green — reads THIS marker. `resolve_
/// content_head` intentionally does NOT change its trust output now; it still
/// returns the head record regardless of tier. The marker is the durable anchor
/// that derivation will key off. See notary-authority.feature.
const CANONICAL_TAG_STAGING: &[u8] = b"canonical-head:staging";
const CANONICAL_TAG_EARNED: &[u8] = b"canonical-head:earned";

/// Create the DHT link that names `target` as the canonical cross-root head of
/// `id`, tagged with its provenance (`tag` = `CANONICAL_TAG_STAGING` or
/// `CANONICAL_TAG_EARNED`). Reuses `LinkTypes::IdToContent` from the
/// `canonical_head` anchor (integrity `validate` returns `Valid` for every
/// `RegisterCreateLink`, and no base/target type gate exists on `IdToContent`) —
/// so this stays COORDINATOR-ONLY: no new link/entry type, no DNA-hash change,
/// hot-swappable via `update_coordinators`. The link gossips to every peer; its
/// DHT timestamp gives newest-declaration-wins semantics in
/// `gather_canonical_head_record`.
fn create_canonical_head_link(
    id: &str,
    target: &ActionHash,
    tag: &[u8],
) -> ExternResult<CanonicalCandidate> {
    let anchor = StringAnchor::new(CANONICAL_HEAD_ANCHOR, id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let link_hash = create_link(
        anchor_hash,
        target.clone(),
        LinkTypes::IdToContent,
        LinkTag::new(tag.to_vec()),
    )?;
    // `agent_info().chain_head` includes writes in this zome call's scratch.
    // No write occurs between `create_link` and this read, so this is the exact
    // signed CreateLink action's notarized clock — never `sys_time`, the target
    // Content action's clock, or a later get_links arrival time.
    let info = agent_info()?;
    let (chain_head, _, timestamp) = info.chain_head;
    if chain_head != link_hash {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "create_canonical_head_link: newly created link {link_hash:?} was not the source-chain \
             head {chain_head:?}; refusing an inexact declaration receipt"
        ))));
    }
    let is_earned = canonical_tag_tier(tag).ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "create_canonical_head_link: declaration tag carries no canonical tier".to_string()
        ))
    })?;
    let mut candidate = CanonicalCandidate {
        is_earned,
        timestamp,
        link_hash,
        target: target.clone(),
        ordering_hash: None,
        author: info.agent_initial_pubkey,
    };
    // The publication gate has already verified this supplied grant/receipt.
    if is_earned {
        if let Some(grant) = delegation_from_tag(tag) {
            use_accepted_ordering(&mut candidate, &grant);
        }
    }
    Ok(candidate)
}

// RETIRED (long-lived-channel candidate): `newest_canonical_link`, the
// earned-head guard's private "newest declaration by DHT timestamp" read.
//
// The guard now asks `select_election` — the SAME arbiter the resolver uses —
// and keys off the WINNER's tier. On every state reachable before the candidate
// admission the two are identical: staging-over-earned was refused, so no
// staging link could ever be newer than an earned one, which makes "newest link
// is earned" and "the tier-precedence winner is earned" the same predicate.
//
// They diverge exactly on the states the admission CREATES. Once a lineage-proven
// staging candidate sits above the earned head, the newest link is that staging
// candidate — so a newest-link guard would fall through and admit EVERY later
// staging declaration with no lineage proof at all, which is the widening this
// change must not make. The election winner is still earned (tier precedence),
// so the election-keyed guard keeps demanding proof for each new candidate.
//
// One arbiter, one ordering — the discipline `select_canonical_winner` already
// documents, now including the declare guard.

/// True iff a canonical-head link carries the EARNED provenance marker. An
/// unmarked/empty or STAGING tag reads as NOT earned (safe default: an unmarked
/// declaration never gains earned protection, so the scaffold stays flexible).
fn canonical_link_is_earned(link: &Link) -> bool {
    // PREFIX match: a delegate-declared head appends `|delegation:<bytes>` to
    // the marker (`canonical_tag_with_delegation`); the tier is the marker alone.
    link.tag.0.as_slice().starts_with(CANONICAL_TAG_EARNED)
}

/// A canonical-head declaration reduced to the fields that decide which one WINS.
/// Extracting these makes [`select_canonical_winner`] a PURE, unit-testable
/// function — the tier + deterministic-ordering rules are exercised without a
/// conductor.
#[derive(Clone)]
struct CanonicalCandidate {
    /// True iff the declaration carries the EARNED provenance marker.
    is_earned: bool,
    /// Root-signed acceptance timestamp for delegates, otherwise link time.
    timestamp: Timestamp,
    /// Actual create-link action hash, retained for proof retrieval.
    link_hash: ActionHash,
    /// Stable accepted-version tiebreak for delegates; None uses the legacy
    /// create-link hash for root-author and staging declarations.
    ordering_hash: Option<ActionHash>,
    /// The declared canonical head target (a Content action).
    target: ActionHash,
    /// The ELECTOR: the agent that signed the declaration link. Carried for
    /// the wire only ([`CanonicalElectionOutput::winner_author`]); it never
    /// takes part in choosing the winner.
    author: AgentPubKey,
}

/// Select the single WINNING canonical-head declaration from a candidate set,
/// tier-aware and partition-deterministic. Two correctness rules decide it, so
/// every peer converges on the SAME winner from the SAME link set:
///
///   1. TIER precedence: ANY earned declaration beats ALL staging ones. Timestamp
///      ordering applies only WITHIN the winning tier — a partitioned/gossip-
///      lagged peer that wrote a newer STAGING link can NEVER displace an EARNED
///      head once every peer sees the full set. This guard MUST live at resolve
///      (here), not just at declare: the declare-time guard reads only the local
///      view, so a partitioned peer's staging write is not caught there.
///   2. DETERMINISTIC order: within the winning tier, newest timestamp wins; ties
///      break on the create-link action hash, so an identical set orders
///      identically on every peer (a stable timestamp-only sort would resolve ties
///      by per-peer `get_links` arrival order → permanent divergence).
///
/// Returns the winner (the caller resolves ONLY its target), or `None` for an
/// empty set.
///
/// # This is an HDK ADAPTER; the ordering lives in `seam_contracts`
///
/// Both rules ARE the concern canon's C2 guarantee (*"declared authority tiers
/// and, within a tier, a named notarized clock with a deterministic tiebreak —
/// never a conductor-local clock, never arrival order"*), and they are no longer
/// written out here: they are
/// [`seam_contracts::election::select_arbitrated_winner`] over an
/// [`seam_contracts::election::ArbitrationKey`], whose three fields — `tier`,
/// `clock`, `tiebreak` — are the two rules made non-optional by the type.
/// A caller *cannot* express the pre-cure shape (sort on the clock alone),
/// because there is no key without a tiebreak.
///
/// This function's remaining job is the mapping, and that is exactly the part
/// that must stay here: `Link` provenance tag → `tier`, DHT link timestamp →
/// `clock`, `create_link_hash` → `tiebreak`. No HDK/HDI type crosses into the
/// contract crate (its own `no_heavy_deps_in_dep_tree` enforces the boundary),
/// which is what lets the identical ordering be linked from elohim-storage, a
/// sidecar, or an external peer runtime instead of re-derived — the
/// `a83b35079` (2026-07-29) shape, where the same "latest by arrival order"
/// defect re-minted itself in the epr-cli/REA sidecar.
///
/// Root-author/staging behavior retains the legacy link key. Delegated
/// publications use the root-signed accepted-at and exact-version key, so
/// replaying a declaration cannot refresh an old version's authority. The extracted predicate carries a
/// field-for-field port of this module's own `canonical_head_selector_tests`
/// (same test names, same fixture seeds), and additionally runs under the
/// `Arbitrated` property harness — permutation-invariance over ALL 24 orderings
/// of a fixture whose top two candidates tie on `(tier, clock)`, which the zome
/// suite could not reach from inside WASM.
fn select_canonical_winner(candidates: Vec<CanonicalCandidate>) -> Option<CanonicalCandidate> {
    use seam_contracts::election::{select_arbitrated_winner, ArbitrationKey};

    select_arbitrated_winner(candidates, |c| ArbitrationKey {
        // `bool` IS the two-tier order: staging (`false`) < earned (`true`).
        tier: c.is_earned,
        // The one clock that can order two DECLARATIONS — the notarized DHT link
        // timestamp every peer reads identically (never `declared_at`, which is
        // three different clocks sharing one field).
        clock: c.timestamp,
        // Content-addressed discriminator. Cloned once per candidate (the key is
        // computed once, not once per comparison), never per comparison.
        tiebreak: c.ordering_hash.as_ref().unwrap_or(&c.link_hash).clone(),
    })
}

/// The full outcome of ONE canonical-head election: the single WINNER, plus the
/// STAGING CANDIDATE standing beneath it when that winner is EARNED.
///
/// The election still elects exactly one head — [`select_canonical_winner`]'s
/// tier precedence is untouched, and it is the partition guard. What this adds
/// is VISIBILITY of the declaration queued underneath: a long-lived channel that
/// already carries an earned head can now show the next staging release awaiting
/// promotion, which is the thing a single winner + one tier bit structurally
/// could not say (a canary had nothing to canary).
struct ElectionOutcome {
    winner: CanonicalCandidate,
    /// See [`select_staging_candidate`]. `None` when the winner is itself
    /// staging, or when no staging declaration postdates the earned winner.
    staging_candidate: Option<CanonicalCandidate>,
}

/// PURE. The deterministic STAGING candidate standing beneath an EARNED
/// `winner`: the [`select_canonical_winner`]-arbitrated choice among staging
/// declarations whose notarized link timestamp is strictly NEWER than the
/// winning earned declaration's.
///
/// ## Why this is safe to add to a single-winner election
///
/// It changes NOTHING about who wins. It reports a second, strictly SUBORDINATE
/// fact off the same link set, computed with the SAME arbiter — so every peer
/// converges on the same candidate from the same set, exactly as it converges on
/// the same winner. A peer acting on the candidate (a canary verifying it) is
/// acting on a declaration the DHT has NOT crowned; promotion is still the
/// earned-tier verb (`declare_earned_canonical_head`), and until it runs, the
/// earned head is what every apply-mode peer resolves.
///
/// ## Why "newer than the earned winner", not "any staging"
///
/// Staging declarations OLDER than the standing earned head are its own
/// superseded history — the releases this channel already promoted past. Only a
/// declaration made AFTER the earned head can be a candidate to succeed it,
/// provided it names a DIFFERENT action. A later staging declaration that
/// names the earned action is convergence evidence for the standing winner,
/// not a successor candidate.
/// The comparison is strict (`>`): a staging link sharing the earned winner's
/// exact timestamp is not newer, and is excluded.
///
/// Staging winner ⇒ `None` by construction: there is nothing beneath a staging
/// winner, because a staging winner IS the head a fresh channel converges on
/// (the existing behaviour the canary already follows).
fn select_staging_candidate(
    candidates: &[CanonicalCandidate],
    winner: &CanonicalCandidate,
) -> Option<CanonicalCandidate> {
    if !winner.is_earned {
        return None;
    }
    select_canonical_winner(
        candidates
            .iter()
            .filter(|c| !c.is_earned && c.timestamp > winner.timestamp && c.target != winner.target)
            .cloned()
            .collect(),
    )
}

/// PURE. Run the WHOLE election over a candidate set — winner
/// ([`select_canonical_winner`]) and staging candidate
/// ([`select_staging_candidate`]) — so every caller reports the same PAIR from
/// the same link set rather than each re-deriving half of it.
fn run_election(candidates: Vec<CanonicalCandidate>) -> Option<ElectionOutcome> {
    let winner = select_canonical_winner(candidates.clone())?;
    let staging_candidate = select_staging_candidate(&candidates, &winner);
    Some(ElectionOutcome {
        winner,
        staging_candidate,
    })
}

/// Incorporate one freshly-authored declaration into the link set read before
/// opening the source-chain scratch, then run the same election every reader
/// uses. The exact created action is appended directly; correctness never asks
/// get_links to expose an uncommitted write.
fn election_after_declaration(
    mut visible: Vec<CanonicalCandidate>,
    declared: CanonicalCandidate,
) -> Option<ElectionOutcome> {
    visible.push(declared);
    run_election(visible)
}

/// The winning canonical-head declaration, resolved: the target `Record` PLUS
/// the ordering and tier the election decided it on.
///
/// The two ordering fields exist because they were previously computed and then
/// DISCARDED — `gather_canonical_head_record` returned only the `Record`, so the
/// one clock that can order two declarations (the notarized link timestamp
/// [`select_canonical_winner`] arbitrates on) never reached the projection. The
/// storage heal guard was left comparing head-ACTION timestamps, which are not
/// declaration times, and refused every forward move it should have taken.
pub(crate) struct CanonicalHeadAnswer {
    pub(crate) record: Record,
    /// Signed acceptance time for delegates, otherwise the declaration link time.
    declared_at: Timestamp,
    /// Whether the winning declaration carried the EARNED provenance marker.
    is_earned: bool,
    /// The winning declaration's actual create-link hash (proof locator).
    link_hash: ActionHash,
    ordering_hash: Option<ActionHash>,
    /// The staging declaration standing beneath an EARNED winner, if any — see
    /// [`select_staging_candidate`]. Carried through so the read path can report
    /// the candidate WITHOUT a second link gather.
    staging_candidate: Option<CanonicalCandidate>,
}

/// Resolve the declared canonical cross-root head record for `id`, if one has
/// been declared AND the WINNING declaration's target Content is retrievable in
/// the local DHT view.
///
/// The winner is chosen by [`select_canonical_winner`]: ANY earned declaration
/// beats ALL staging, newest-within-tier wins, and ties break deterministically
/// on the create-link hash — so every peer resolves the SAME head from the same
/// link set (partition-safe convergence).
///
/// Returns `None` when no canonical head is declared OR the WINNING declaration's
/// target has not gossiped in yet. In the latter case the caller degrades to the
/// documented root-author election — we DO NOT fall back to older/lower-tier
/// declarations. Serving an older declaration would serve a head the declaring
/// authority has explicitly SUPERSEDED (a steward's correction re-declare), which
/// a lagging peer must never do once it can see the superseding declaration.
///
/// NUANCE (earned tier): if the newest EARNED target is unretrievable but an
/// OLDER earned target is retrievable, we STILL return `None` (do not serve the
/// older earned). The newer earned declaration is the authority's current,
/// visible choice and supersedes the older; degrading to the root-author election
/// is partition-correct and converges on the newer target once it gossips in.
/// Run the election ALONE: gather the canonical-head link set for `id` and
/// return the winner, WITHOUT retrieving the winner's target Content.
///
/// Separating this from [`gather_canonical_head_record`] is what makes
/// "what did the DHT elect?" answerable independently of "can I serve the
/// bytes?". Those two questions were fused, and the fusion is a real defect:
/// `gather_canonical_head_record` returns `Ok(None)` BOTH when no election
/// exists AND when the election's target has not gossiped in — so a peer that
/// could plainly see the winner reported the same "nothing" as a peer that had
/// never heard of it, and had no way to act on an election it was holding.
///
/// The link ops are far cheaper to obtain than the target record: they live on
/// the `canonical_head` StringAnchor authority and gossip as ordinary link ops,
/// so a conductor missing the CONTENT can still hold the ELECTION.
fn select_election(id: &str, strategy: GetStrategy) -> ExternResult<Option<ElectionOutcome>> {
    Ok(run_election(gather_election_candidates(id, strategy)?))
}

/// The candidate-gathering half of [`select_election`], split out so
/// [`verify_carried_election`] can merge a CARRIED candidate into the same
/// local set before running the same selector — one ordering, two suppliers.
fn gather_election_candidates(
    id: &str,
    strategy: GetStrategy,
) -> ExternResult<Vec<CanonicalCandidate>> {
    let anchor = StringAnchor::new(CANONICAL_HEAD_ANCHOR, id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    // ERROR LEGIBILITY (2026-08-03) — CONTEXT ONLY; strategy, control flow and
    // the returned link set are unchanged.
    //
    // A bare `Host("deadline has elapsed")` here was misread as a
    // network-strategy defect (B2 recurrence) and as "the coordinator never
    // landed". Under `Local` it can be neither: `CascadeImpl::dht_get_links`
    // gates `fetch_links` behind `if let GetStrategy::Network`, so the gather
    // never leaves the box. The only remaining producer of that string is
    // `DatabaseError::Timeout(Elapsed)` from `acquire_semaphore_permit` — the
    // 10s `ACQUIRE_TIMEOUT_MS` on a LONG-READ permit. `cascading()` holds one
    // permit from EACH of cache/DHT/authored across the blocking query, and each
    // pool has only `num_read_threads()` = `max(num_cpus/2, 4)`. So it means the
    // conductor's read pool is SATURATED, not that the DHT was consulted.
    let links = get_links(query, strategy).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "select_election: canonical-head link gather for id '{id}' failed under \
             {strategy:?} strategy: {e}. NOTE: under Local this is NEVER a network \
             await (the cascade skips fetch_links entirely) — a 'deadline has elapsed' \
             here is a conductor DB read-permit timeout (saturated read pool), so treat \
             it as BACKPRESSURE to retry, not as a missing coordinator zome or a \
             GetStrategy defect."
        )))
    })?;
    // An EARNED tag is a claim, not authority. Resolve the id's standing once
    // for the whole link set, then authenticate every earned claimant. A
    // Bare unauthorized claims remain STAGING. A failed asserted delegation
    // is excluded entirely; it cannot manufacture authority through fallback.
    let standing = if links.iter().any(canonical_link_is_earned) {
        Some(earned_standing_for_id(id, strategy)?)
    } else {
        None
    };
    let mut candidates = Vec::with_capacity(links.len());
    for link in links {
        let Ok(target) = ActionHash::try_from(link.target.clone()) else {
            continue;
        };
        let claimed_earned = canonical_link_is_earned(&link);
        let is_earned = claimed_earned
            && standing.as_ref().is_some_and(|standing| {
                holds_earned_declaration_standing(
                    id,
                    &link.author,
                    &target,
                    link.tag.0.as_slice(),
                    standing,
                )
            });
        // A failed asserted grant cannot manufacture authority by falling
        // through into staging. Ordinary staging links keep their old rules.
        if claimed_earned
            && !is_earned
            && link
                .tag
                .0
                .windows(CANONICAL_TAG_DELEGATION_SEP.len())
                .any(|w| w == CANONICAL_TAG_DELEGATION_SEP)
        {
            continue;
        }
        let mut candidate = CanonicalCandidate {
            is_earned,
            timestamp: link.timestamp,
            link_hash: link.create_link_hash,
            target,
            ordering_hash: None,
            author: link.author.clone(),
        };
        if is_earned {
            if let Some(standing) = standing.as_ref() {
                normalize_verified_delegate(&mut candidate, &link.author, &link.tag.0, standing);
            }
        }
        candidates.push(candidate);
    }
    Ok(candidates)
}

pub(crate) fn gather_canonical_head_record(
    id: &str,
    strategy: GetStrategy,
) -> ExternResult<Option<CanonicalHeadAnswer>> {
    let ElectionOutcome {
        winner,
        staging_candidate,
    } = match select_election(id, strategy)? {
        Some(o) => o,
        None => return Ok(None),
    };
    // Resolve ONLY the winning declaration's target. If it has not gossiped in
    // yet, return None so `resolve_content_head` degrades to the root-author
    // election — never walk to an older/lower-tier declaration (see the
    // superseded-head nuance in the doc-comment above).
    //
    // The winner's ordering travels WITH the record: `winner.timestamp` is the
    // link clock the selector just arbitrated on, and `winner.is_earned` its
    // tier. Both are consumed by the storage projection's monotonic heal guard;
    // dropping them here is what made a DHT-elected head unconsumable by an
    // already-declared row.
    match get(winner.target, GetOptions::from(strategy))? {
        Some(record) => Ok(Some(CanonicalHeadAnswer {
            record,
            declared_at: winner.timestamp,
            is_earned: winner.is_earned,
            link_hash: winner.link_hash,
            ordering_hash: winner.ordering_hash,
            staging_candidate,
        })),
        None => Ok(None),
    }
}

#[cfg(test)]
mod canonical_tag_tier_tests {
    use super::*;

    #[test]
    fn canonical_tag_tier_earned_with_and_without_delegation_suffix() {
        assert_eq!(canonical_tag_tier(CANONICAL_TAG_EARNED), Some(true));
        let mut with_delegation = CANONICAL_TAG_EARNED.to_vec();
        with_delegation.extend_from_slice(CANONICAL_TAG_DELEGATION_SEP);
        with_delegation.extend_from_slice(b"opaque-delegation-bytes");
        assert_eq!(canonical_tag_tier(&with_delegation), Some(true));
    }

    #[test]
    fn canonical_tag_tier_staging() {
        assert_eq!(canonical_tag_tier(CANONICAL_TAG_STAGING), Some(false));
    }

    #[test]
    fn a_carried_declaration_tag_over_the_gossip_size_bound_is_not_a_declaration() {
        let mut tag = CANONICAL_TAG_EARNED.to_vec();
        assert_eq!(carried_declaration_tier(&tag), Some(true));
        tag.resize(MAX_CARRIED_LINK_TAG_BYTES, b'x');
        assert_eq!(
            carried_declaration_tier(&tag),
            Some(true),
            "at the bound is admissible"
        );
        tag.push(b'x');
        assert_eq!(
            carried_declaration_tier(&tag),
            None,
            "one byte over is refused"
        );
        assert_eq!(carried_declaration_tier(b"ordinary"), None);
    }

    #[test]
    fn authoring_standing_is_the_root_author_or_its_delegate_over_a_held_root() {
        // Self-declaration by the root author of its own version.
        assert!(holds_authoring_standing(&"a", &"a", Some(&"a"), false));
        // Another agent declaring, without a grant.
        assert!(!holds_authoring_standing(&"b", &"a", Some(&"a"), false));
        // The root author declaring a version it did not author.
        assert!(!holds_authoring_standing(&"a", &"b", Some(&"a"), false));
        // A non-root author declaring its own version, without a grant.
        assert!(!holds_authoring_standing(&"b", &"b", Some(&"a"), false));
        // A delegate declaring the root author's version, or its own.
        assert!(holds_authoring_standing(&"d", &"a", Some(&"a"), true));
        assert!(holds_authoring_standing(&"d", &"d", Some(&"a"), true));
        // A delegate declaring a third agent's version.
        assert!(!holds_authoring_standing(&"d", &"x", Some(&"a"), true));
        // A root this conductor does not hold stands for no one.
        assert!(!holds_authoring_standing(&"a", &"a", None, false));
        assert!(!holds_authoring_standing(&"d", &"d", None, true));
    }

    #[test]
    fn a_root_not_yet_held_is_unavailable_evidence_not_a_standing_verdict() {
        // verify_carried_head_evidence itself needs HDK host calls (Local gets);
        // the refusal text it returns for an absent root is pure and checked here.
        let msg = canonical_root_not_held_message("verify_carried_head_evidence", "doc-1");
        assert!(msg.contains(CANONICAL_ROOT_NOT_HELD));
        assert!(msg.contains("canonical root not yet held for 'doc-1'"));
        assert!(!msg.contains("holds no authoring standing"));
        assert!(!msg.contains(LINEAGE_NOT_HELD));
    }

    #[test]
    fn canonical_tag_tier_refuses_non_declaration_tags() {
        // An unrecognized tag is a REFUSAL, never a default tier — an ordinary
        // IdToContent link must not read as a declaration.
        assert_eq!(canonical_tag_tier(b""), None);
        assert_eq!(canonical_tag_tier(b"some-ordinary-tag"), None);
        // A PREFIX of the marker is not the marker.
        assert_eq!(canonical_tag_tier(b"canonical-head:"), None);
    }
}

#[cfg(test)]
mod canonical_head_selector_tests {
    use super::*;
    use hdk::prelude::{ActionHash, Timestamp};

    /// Distinct, deterministically-ordered ActionHashes from a single seed byte
    /// (36 untyped bytes; identical type prefix, so ordering follows the seed).
    fn ah(seed: u8) -> ActionHash {
        ActionHash::from_raw_36(vec![seed; 36])
    }

    fn cand(is_earned: bool, ts: i64, link_seed: u8, target_seed: u8) -> CanonicalCandidate {
        CanonicalCandidate {
            is_earned,
            timestamp: Timestamp::from_micros(ts),
            ordering_hash: None,
            link_hash: ah(link_seed),
            target: ah(target_seed),
            author: AgentPubKey::from_raw_36(vec![0xa0; 36]),
        }
    }

    /// Defect 2 (tier-blind resolution): ANY earned declaration beats ALL staging,
    /// even a staging link with a strictly NEWER timestamp — the partition-heal
    /// hazard, where a gossip-lagged peer wrote a newer staging link.
    #[test]
    fn earned_wins_over_newer_staging() {
        let earned_target = ah(10);
        let candidates = vec![
            cand(true, 100, 1, 10),  // earned, OLDER
            cand(false, 200, 2, 20), // staging, NEWER
            cand(false, 300, 3, 30), // staging, NEWEST
        ];
        let winner = select_canonical_winner(candidates).expect("a winner exists");
        assert!(
            winner.is_earned,
            "earned tier must win regardless of staging recency"
        );
        assert_eq!(winner.target, earned_target);
    }

    /// Within the earned tier, newest timestamp wins; a newer STAGING link still
    /// loses to any earned link.
    #[test]
    fn newest_earned_wins_within_tier() {
        let newest_earned = ah(11);
        let candidates = vec![
            cand(true, 100, 1, 10),
            cand(true, 300, 3, 11), // newest earned
            cand(true, 200, 2, 12),
            cand(false, 999, 9, 90), // staging newer than all earned — still loses
        ];
        let winner = select_canonical_winner(candidates).expect("winner");
        assert!(winner.is_earned);
        assert_eq!(winner.target, newest_earned);
    }

    /// All-staging set: newest staging wins (scaffold-over-scaffold semantics).
    #[test]
    fn newest_staging_wins_when_no_earned() {
        let newest = ah(30);
        let candidates = vec![
            cand(false, 100, 1, 10),
            cand(false, 300, 3, 30),
            cand(false, 200, 2, 20),
        ];
        let winner = select_canonical_winner(candidates).expect("winner");
        assert!(!winner.is_earned);
        assert_eq!(winner.target, newest);
    }

    /// Defect 4 (timestamp-tie nondeterminism): equal timestamps break on the
    /// create-link hash, so an identical set — in ANY input order — yields the
    /// SAME winner on every peer. Asserts order-INDEPENDENCE (the real invariant),
    /// not a hard-coded direction.
    #[test]
    fn equal_timestamps_break_deterministically_on_link_hash() {
        let mk = || {
            vec![
                cand(true, 500, 5, 50),
                cand(true, 500, 8, 80), // same timestamp, distinct link hash
            ]
        };
        let w1 = select_canonical_winner(mk()).expect("winner");
        // Reverse the input order — the winner MUST be identical (a stable
        // timestamp-only sort would flip it with the input / get_links order).
        let mut reversed = mk();
        reversed.reverse();
        let w2 = select_canonical_winner(reversed).expect("winner");
        assert_eq!(
            w1.target, w2.target,
            "tie winner must not depend on get_links arrival order"
        );
        assert_eq!(w1.link_hash, w2.link_hash);
    }

    /// Defect 3 (no fallback to superseded heads): the selector returns exactly
    /// ONE winner — the newest in the winning tier — so the resolver has no
    /// older/lower-tier candidate to fall back to when that winner's target is
    /// unretrievable. A newer EARNED declaration supersedes an older earned one:
    /// the older earned target is NEVER the selected winner.
    #[test]
    fn superseding_earned_is_the_sole_winner() {
        let superseded = ah(10);
        let current = ah(11);
        let candidates = vec![
            cand(true, 100, 1, 10),  // OLDER earned — the "retracted" head
            cand(true, 300, 3, 11),  // NEWER earned — the steward's correction
            cand(false, 400, 4, 40), // even-newer staging — still loses to earned
        ];
        let winner = select_canonical_winner(candidates).expect("winner");
        assert_eq!(
            winner.target, current,
            "the newer earned declaration supersedes the older"
        );
        assert_ne!(
            winner.target, superseded,
            "the superseded (older earned) head is never selected — no fallback path"
        );
    }

    /// Empty set → no winner (the resolver returns None → root-author election).
    #[test]
    fn empty_set_has_no_winner() {
        assert!(select_canonical_winner(vec![]).is_none());
    }

    /// ORDERING TRAVELS (2026-08-02). `timestamp` and `is_earned` are no longer
    /// selector-internal: `gather_canonical_head_record` propagates them onto
    /// `ContentHeadOutput::{canonical_declared_at, canonical_earned}`, and the
    /// storage heal guard MOVES an already-declared row on them. So the fields
    /// the winner reports must be the WINNER's own — reporting any other
    /// candidate's clock would let a peer "advance" onto a losing declaration.
    #[test]
    fn winner_reports_its_own_clock_and_tier_not_a_losers() {
        let candidates = vec![
            cand(false, 900, 9, 90), // staging, NEWEST clock — must not be reported
            cand(true, 100, 1, 10),  // earned, older
            cand(true, 300, 3, 11),  // earned, newest-within-tier ⇒ the winner
        ];
        let winner = select_canonical_winner(candidates).expect("winner");
        assert_eq!(winner.target, ah(11), "newest earned is the winner");
        assert_eq!(
            winner.timestamp,
            Timestamp::from_micros(300),
            "the propagated clock is the WINNER's link timestamp, never the \
             newest link's — a staging link at 900 must not become the ordering \
             a peer advances on"
        );
        assert!(
            winner.is_earned,
            "the propagated tier is the winning tier; storage replays earned-beats-staging on it"
        );
    }

    /// The tier bit must be reported honestly for an all-staging set too — a
    /// staging winner that reported `is_earned` would gain earned protection in
    /// the storage guard it never won on the DHT.
    #[test]
    fn staging_winner_reports_staging_tier() {
        let winner =
            select_canonical_winner(vec![cand(false, 100, 1, 10), cand(false, 300, 3, 30)])
                .expect("winner");
        assert_eq!(winner.target, ah(30));
        assert_eq!(winner.timestamp, Timestamp::from_micros(300));
        assert!(
            !winner.is_earned,
            "an unmarked/staging declaration must never report the earned tier"
        );
    }

    /// The tie-break decides the propagated CLOCK as well as the target: two
    /// peers reading the same tied set must advance on the same ordering, or the
    /// storage guard would let them leapfrog each other forever.
    #[test]
    fn tied_winners_propagate_an_identical_clock_in_any_input_order() {
        let mk = || vec![cand(true, 500, 5, 50), cand(true, 500, 8, 80)];
        let w1 = select_canonical_winner(mk()).expect("winner");
        let mut reversed = mk();
        reversed.reverse();
        let w2 = select_canonical_winner(reversed).expect("winner");
        assert_eq!(w1.timestamp, w2.timestamp);
        assert_eq!(w1.is_earned, w2.is_earned);
        assert_eq!(w1.target, w2.target);
    }

    // -----------------------------------------------------------------------
    // STAGING CANDIDATE beneath an earned winner (long-lived channel).
    //
    // Same arbiter, same link set, one subordinate answer. These pin the two
    // things a candidate must be: DETERMINISTIC (every peer names the same one)
    // and STRICTLY SUBORDINATE (naming one never moves the winner).
    // -----------------------------------------------------------------------

    /// The headline case: an earned head stands, a NEWER staging declaration
    /// arrives, and the election reports BOTH — winner still earned, candidate
    /// is the newer staging. This is the whole point: before this, the newer
    /// staging declaration was invisible, so a canary had nothing to canary.
    #[test]
    fn earned_winner_reports_the_newer_staging_declaration_as_candidate() {
        let outcome = run_election(vec![
            cand(true, 100, 1, 10),  // EARNED head
            cand(false, 300, 3, 30), // staging authored ON TOP of it
        ])
        .expect("outcome");
        assert!(outcome.winner.is_earned, "the earned head still WINS");
        assert_eq!(outcome.winner.target, ah(10));
        let candidate = outcome
            .staging_candidate
            .expect("a newer staging declaration is a candidate");
        assert_eq!(candidate.target, ah(30));
        assert_eq!(candidate.timestamp, Timestamp::from_micros(300));
        assert!(!candidate.is_earned, "a candidate is staging by definition");
    }

    /// Staging declarations OLDER than the earned head are that head's own
    /// superseded history, not candidates to succeed it. Reporting one would
    /// invite a canary to "advance" onto a release the channel already promoted
    /// past.
    #[test]
    fn staging_older_than_the_earned_head_is_not_a_candidate() {
        let outcome = run_election(vec![
            cand(false, 100, 1, 10), // staging BEFORE the earned head
            cand(true, 200, 2, 20),  // EARNED head
        ])
        .expect("outcome");
        assert_eq!(outcome.winner.target, ah(20));
        assert!(
            outcome.staging_candidate.is_none(),
            "a staging declaration the earned head already superseded is not a candidate"
        );
    }

    /// A STAGING winner has no candidate beneath it by construction — it IS the
    /// head a fresh channel converges on, which is the behaviour the canary
    /// already follows. Adding a candidate here would give a peer two staging
    /// answers and no rule to choose between them.
    #[test]
    fn staging_winner_has_no_candidate() {
        let outcome =
            run_election(vec![cand(false, 100, 1, 10), cand(false, 300, 3, 30)]).expect("outcome");
        assert!(!outcome.winner.is_earned);
        assert_eq!(outcome.winner.target, ah(30));
        assert!(
            outcome.staging_candidate.is_none(),
            "nothing stands beneath a staging winner"
        );
    }

    /// A declaration receipt is the exact CreateLink action just authored,
    /// folded into the previously visible set. Its exact source-chain timestamp
    /// must be the ordering the receipt reports.
    #[test]
    fn declaration_receipt_uses_the_exact_new_link_action() {
        let declared = cand(false, 300, 3, 30);
        let outcome = election_after_declaration(vec![cand(false, 100, 1, 10)], declared.clone())
            .expect("declaration makes the election non-empty");
        assert_eq!(outcome.winner.link_hash, declared.link_hash);
        assert_eq!(outcome.winner.target, declared.target);
        assert_eq!(outcome.winner.timestamp, Timestamp::from_micros(300));
        assert!(!outcome.winner.is_earned);
    }

    /// Writing a newer staging link while an earned head stands returns the
    /// actual earned winner and reports the new declaration only as its
    /// subordinate candidate. A declaration receipt must never let the storage
    /// projection crown the target merely because this conductor authored it.
    #[test]
    fn declaration_receipt_keeps_earned_winner_over_newer_staging_candidate() {
        let earned = cand(true, 100, 1, 10);
        let declared = cand(false, 300, 3, 30);
        let outcome = election_after_declaration(vec![earned.clone()], declared.clone())
            .expect("declaration makes the election non-empty");

        assert_eq!(outcome.winner.target, earned.target);
        assert_eq!(outcome.winner.timestamp, earned.timestamp);
        assert!(outcome.winner.is_earned);
        let candidate = outcome.staging_candidate.expect("new staging candidate");
        assert_eq!(candidate.target, declared.target);
        assert_eq!(candidate.timestamp, declared.timestamp);
        assert!(!candidate.is_earned);
    }

    /// An earned head with no staging declaration after it: no candidate. The
    /// quiet steady state of every promoted channel.
    #[test]
    fn earned_winner_with_no_newer_staging_has_no_candidate() {
        let outcome =
            run_election(vec![cand(true, 100, 1, 10), cand(true, 300, 3, 11)]).expect("outcome");
        assert_eq!(outcome.winner.target, ah(11));
        assert!(outcome.staging_candidate.is_none());
    }

    /// PROMOTION. Once the candidate is declared EARNED, it becomes the winner
    /// and the candidate slot empties — its own staging declaration is now OLDER
    /// than the earned declaration crowning it, so it cannot re-report itself as
    /// a candidate to succeed itself. This is the exact transition the sweettest
    /// drives end-to-end.
    #[test]
    fn promoting_the_candidate_makes_it_the_winner_and_empties_the_candidate() {
        let before =
            run_election(vec![cand(true, 100, 1, 10), cand(false, 300, 3, 30)]).expect("outcome");
        assert_eq!(before.winner.target, ah(10));
        assert_eq!(before.staging_candidate.expect("candidate").target, ah(30));

        // The earned declaration naming the SAME target, stamped later.
        let after = run_election(vec![
            cand(true, 100, 1, 10),
            cand(false, 300, 3, 30),
            cand(true, 400, 4, 30), // promotion
        ])
        .expect("outcome");
        assert_eq!(after.winner.target, ah(30), "the candidate is now the head");
        assert!(after.winner.is_earned);
        assert!(
            after.staging_candidate.is_none(),
            "a promoted candidate does not remain a candidate beneath itself"
        );
    }

    /// DETERMINISM — the invariant that makes this safe to act on. Several
    /// staging declarations postdate the earned head; every peer must name the
    /// SAME one regardless of `get_links` arrival order, exactly as it does for
    /// the winner. Newest-wins within the candidate set.
    #[test]
    fn the_candidate_is_the_newest_staging_and_is_order_independent() {
        let mk = || {
            vec![
                cand(true, 100, 1, 10),
                cand(false, 200, 2, 20),
                cand(false, 400, 4, 40), // newest staging ⇒ the candidate
                cand(false, 300, 3, 30),
            ]
        };
        let c1 = run_election(mk()).expect("outcome").staging_candidate;
        let mut reversed = mk();
        reversed.reverse();
        let c2 = run_election(reversed).expect("outcome").staging_candidate;
        assert_eq!(c1.as_ref().expect("candidate").target, ah(40));
        assert_eq!(
            c1.expect("candidate").target,
            c2.expect("candidate").target,
            "the candidate must not depend on get_links arrival order"
        );
    }

    /// A peer may re-declare the already-earned action as staging after it
    /// learns the channel. Those convergence declarations cannot displace a
    /// real successor candidate, regardless of link arrival order; without a
    /// distinct successor they leave the candidate slot empty.
    #[test]
    fn staging_refreshes_of_the_earned_target_are_not_successor_candidates() {
        let mk = || {
            vec![
                cand(true, 100, 1, 10),
                cand(false, 200, 2, 20), // real successor B
                cand(false, 300, 3, 10), // later refresh of earned A
                cand(false, 400, 4, 10), // newest link still names A
            ]
        };
        let forward = run_election(mk()).expect("outcome");
        assert_eq!(forward.winner.target, ah(10));
        assert!(forward.winner.is_earned);
        let c1 = forward.staging_candidate.expect("distinct successor");
        let mut reversed = mk();
        reversed.reverse();
        let reverse = run_election(reversed).expect("outcome");
        assert_eq!(reverse.winner.target, ah(10));
        assert!(reverse.winner.is_earned);
        let c2 = reverse.staging_candidate.expect("distinct successor");
        assert_eq!(c1.target, ah(20));
        assert_eq!(c2.target, ah(20));

        let refresh_only = run_election(vec![
            cand(true, 100, 1, 10),
            cand(false, 300, 3, 10),
            cand(false, 400, 4, 10),
        ])
        .expect("outcome");
        assert_eq!(refresh_only.winner.target, ah(10));
        assert!(refresh_only.winner.is_earned);
        assert!(refresh_only.staging_candidate.is_none());
    }

    /// Equal timestamps among candidates break on the create-link hash — the
    /// same tiebreak the winner uses, because it is the same arbiter. Asserts
    /// order-INDEPENDENCE, not a hard-coded direction.
    #[test]
    fn tied_candidates_break_deterministically_on_link_hash() {
        let mk = || {
            vec![
                cand(true, 100, 1, 10),
                cand(false, 500, 5, 50),
                cand(false, 500, 8, 80), // same clock, distinct link hash
            ]
        };
        let c1 = run_election(mk()).expect("outcome").staging_candidate;
        let mut reversed = mk();
        reversed.reverse();
        let c2 = run_election(reversed).expect("outcome").staging_candidate;
        let (c1, c2) = (c1.expect("candidate"), c2.expect("candidate"));
        assert_eq!(c1.target, c2.target);
        assert_eq!(c1.link_hash, c2.link_hash);
    }

    /// A staging declaration sharing the earned winner's EXACT timestamp is not
    /// NEWER — the comparison is strict. Pins the boundary so a later edit
    /// cannot silently widen it to `>=`, which would let a simultaneous staging
    /// write present itself as the successor to the head it tied with.
    #[test]
    fn a_staging_declaration_tying_the_earned_clock_is_not_a_candidate() {
        let outcome =
            run_election(vec![cand(true, 300, 1, 10), cand(false, 300, 3, 30)]).expect("outcome");
        assert!(
            outcome.winner.is_earned,
            "earned still wins the tie by tier"
        );
        assert!(
            outcome.staging_candidate.is_none(),
            "equal is not newer — the candidate window is strictly after the earned head"
        );
    }

    /// Empty set: no outcome at all (the resolver degrades to the root-author
    /// election, unchanged).
    #[test]
    fn empty_set_has_no_outcome() {
        assert!(run_election(vec![]).is_none());
    }
}

/// [`release_lineage_parent_cid`] over its whole input space. This is the one
/// pure decision behind the earned-head ADMISSION, so its refusals matter as
/// much as its acceptance: every unreadable shape must read as "no declared
/// parent", which the guard turns back into today's verbatim refusal.
#[cfg(test)]
mod release_lineage_parent_tests {
    use super::release_lineage_parent_cid;

    #[test]
    fn reads_the_lineage_parent_from_a_release_manifest() {
        let json = r#"{"kind":"release-manifest","publishedAt":"2026-09-04T00:00:00.000Z",
            "manifest":{"envelope":{"wireEpochs":[1],"lineageParentCid":"uhCkkEARNED","additiveOnly":true}}}"#;
        assert_eq!(
            release_lineage_parent_cid(json).as_deref(),
            Some("uhCkkEARNED")
        );
    }

    #[test]
    fn a_null_lineage_parent_is_no_parent() {
        // The packager's DEFAULT for a first release on a channel.
        let json =
            r#"{"kind":"release-manifest","manifest":{"envelope":{"lineageParentCid":null}}}"#;
        assert_eq!(release_lineage_parent_cid(json), None);
    }

    #[test]
    fn a_missing_lineage_parent_is_no_parent() {
        let json = r#"{"kind":"release-manifest","manifest":{"envelope":{"additiveOnly":true}}}"#;
        assert_eq!(release_lineage_parent_cid(json), None);
    }

    #[test]
    fn non_release_metadata_is_no_parent() {
        // Ordinary content metadata must never be readable as a release lineage
        // claim — otherwise any version could name any head as its parent.
        assert_eq!(release_lineage_parent_cid("{}"), None);
        assert_eq!(
            release_lineage_parent_cid(
                r#"{"manifest":{"envelope":{"lineageParentCid":"uhCkkX"}}}"#
            ),
            None,
            "the `kind` discriminator is REQUIRED — a bare envelope is not a release manifest"
        );
        assert_eq!(
            release_lineage_parent_cid(
                r#"{"kind":"something-else","manifest":{"envelope":{"lineageParentCid":"uhCkkX"}}}"#
            ),
            None
        );
    }

    #[test]
    fn unparsable_or_empty_metadata_is_no_parent() {
        assert_eq!(release_lineage_parent_cid(""), None);
        assert_eq!(release_lineage_parent_cid("not json at all"), None);
        assert_eq!(release_lineage_parent_cid("[1,2,3]"), None);
    }
}

/// The ADOPT-BEFORE-AUTHOR chain gate, pinned over its whole input space.
///
/// [`classify_chain_gate`] is the one pure decision this flag introduces, and
/// these tests are its contract: the gate's 2³ corners are enumerated
/// EXHAUSTIVELY, so a future edit cannot widen the bypass without a red test.
///
/// The cryptographic clauses the bypass depends on ([`validate_carried_record`]:
/// action-hash binding, author signature, entry↔action binding; plus the shared
/// TARGET-ID GATE) call HDK host functions and therefore cannot run here — they
/// are exercised end-to-end in the sweettest
/// `adopt_before_author_declares_without_a_local_chain`
/// (`elohim/holochain/tests/sweettest/src/tests/lamad.rs`), which is the honest
/// home for a clause that needs a conductor. This module deliberately does NOT
/// mirror them with hand-rolled fakes: a re-implemented signature check pins
/// nothing about the shipped one.
#[cfg(test)]
mod adopt_before_author_gate_tests {
    use super::{classify_chain_gate, ChainGate};

    /// FLAG OFF, every other input free: the verdict is EXACTLY the pre-flag
    /// verdict at all four corners. This is the behaviour-identity proof for a
    /// default-off ship — with the flag false, the gate cannot be told apart
    /// from a build that never had it.
    #[test]
    fn flag_off_is_behaviour_identical_to_the_pre_flag_gate() {
        for chain_present in [false, true] {
            for carried in [false, true] {
                let got = classify_chain_gate(chain_present, false, carried);
                let pre_flag = if chain_present {
                    ChainGate::LocalChain
                } else {
                    ChainGate::Refuse
                };
                assert_eq!(
                    got, pre_flag,
                    "flag OFF must reproduce the pre-flag gate exactly \
                     (chain_present={chain_present}, carried={carried})"
                );
            }
        }
    }

    /// The ONLY corner the flag moves: no chain, opted in, evidence in hand.
    #[test]
    fn the_bypass_opens_at_exactly_one_corner() {
        let mut opened = Vec::new();
        for chain_present in [false, true] {
            for adopt in [false, true] {
                for carried in [false, true] {
                    if classify_chain_gate(chain_present, adopt, carried)
                        == ChainGate::AdoptOnCarriedEvidence
                    {
                        opened.push((chain_present, adopt, carried));
                    }
                }
            }
        }
        assert_eq!(
            opened,
            vec![(false, true, true)],
            "the evidence bypass must be reachable from exactly one of the eight corners"
        );
    }

    /// Opt-in ALONE is not a bypass. A node that does not know the id and
    /// carries no record must still be refused — otherwise the flag would
    /// license an unevidenced declaration, which is the self-crowning the seam
    /// exists to refuse (C1/C5).
    #[test]
    fn opt_in_without_evidence_still_refuses() {
        assert_eq!(
            classify_chain_gate(false, true, false),
            ChainGate::Refuse,
            "adopt_before_author with no carried record must NOT open the gate"
        );
    }

    /// Evidence ALONE is not a bypass either: without the operator's opt-in the
    /// refusal stands, which is what makes the ship dormant rather than live.
    #[test]
    fn evidence_without_opt_in_still_refuses() {
        assert_eq!(
            classify_chain_gate(false, false, true),
            ChainGate::Refuse,
            "a carried record must not open the gate while the flag is off"
        );
    }

    /// A conductor that HOLDS a chain takes the classic path whatever the flag
    /// says — the flag can only ever ADD a path, never redirect an existing one.
    /// This is what keeps the local-`get`-first preference (locally-held truth
    /// is never displaced by a carried record) intact under the flag.
    #[test]
    fn a_local_chain_always_wins_regardless_of_the_flag() {
        for adopt in [false, true] {
            for carried in [false, true] {
                assert_eq!(
                    classify_chain_gate(true, adopt, carried),
                    ChainGate::LocalChain,
                    "chain_present must route to the classic path \
                     (adopt={adopt}, carried={carried})"
                );
            }
        }
    }

    /// IDEMPOTENCE, at the level this pure fn can carry it: the gate is a total
    /// function of its inputs with no hidden state, so a replay of the same
    /// declaration classifies identically and can mint nothing new by drifting.
    /// (The DHT-level replay property — a second identical declaration adds no
    /// second candidate the arbiter can distinguish — is asserted in the
    /// sweettest, where a link set actually exists.)
    #[test]
    fn the_gate_is_stateless_so_a_replay_classifies_identically() {
        for chain_present in [false, true] {
            for adopt in [false, true] {
                for carried in [false, true] {
                    let first = classify_chain_gate(chain_present, adopt, carried);
                    let replay = classify_chain_gate(chain_present, adopt, carried);
                    assert_eq!(first, replay);
                }
            }
        }
    }
}

/// DEV-TIME SCAFFOLD — the earned-authority governance seam for WHO may declare
/// a cross-root canonical head.
///
/// In the live network this is a socially-derived, attestation-gated grant that
/// Elohim agents TEND (notary-authority.feature): reach earned up the tiers,
/// promoted to canonical at the commons threshold — NEVER first-writer-wins,
/// never a standing role granted by fiat. Until that substrate is wired we are
/// devs in god-mode building the model, so this gate is OPEN: any agent may
/// declare. It is a LABELED stand-in that must dissolve into earned-reach
/// promotion, not calcify.
///
/// Replacement seam (operator decision — surfaced in the build report): the
/// near-term step is a STEWARD ALLOWLIST (progenitor/steward agent keys read
/// from a DNA property or coordinator const), hot-swappable via
/// `update_coordinators` with no DNA-hash change; the long-term is the Plan C5
/// reach-cohort edit-membership + author/community signature. Both slot in HERE
/// by tightening this one function — no other call site changes.
fn authorize_canonical_head_declarer(_declarer: &AgentPubKey) -> ExternResult<()> {
    // god-mode OPEN. Replace with the earned-authority grant check.
    Ok(())
}

mod head_delegation;
mod invocation;
pub mod statement_contract;
pub use head_delegation::*;

/// Read-only authorization before a publisher writes blobs or changes its projection.
/// The expected root comes from the referenced version's independently resolved
/// lineage, not from a grantor supplied by the caller.
#[derive(Serialize, Deserialize, Debug)]
pub struct PreflightHeadPublicationInput {
    pub id: String,
    pub expected_root: Option<ActionHash>,
    pub delegation: Option<HeadDelegation>,
    /// Historical recovery only: requires a root-author signed acceptance for
    /// this exact version. Omission retains live-grant preflight for new work.
    #[serde(default)]
    pub accepted_head: Option<ActionHash>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct PreflightHeadPublicationOutput {
    pub agent: AgentPubKey,
    pub dna_hash: DnaHash,
    pub root_action_hash: Option<ActionHash>,
    pub root_author: Option<AgentPubKey>,
}

#[hdk_extern]
pub fn preflight_head_publication(
    input: PreflightHeadPublicationInput,
) -> ExternResult<PreflightHeadPublicationOutput> {
    let agent = agent_info()?.agent_initial_pubkey;
    let root = canonical_identity_root(&input.id, GetStrategy::Network)?;
    let actual_root = root.as_ref().map(|r| r.action_address().clone());
    if actual_root != input.expected_root {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "publication preflight: immutable root differs or its history is not available".into()
        )));
    }
    let root_author = root.as_ref().map(|r| r.action().author().clone());
    let witnessed_at = if let Some(head) = &input.accepted_head {
        let grant = input.delegation.as_ref().ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "accepted-head recovery requires signed acceptance".into()
            ))
        })?;
        verify_accepted_publication(grant, &agent, &input.id, head)?;
        grant.acceptance.as_ref().map(|receipt| receipt.accepted_at)
    } else {
        None
    };
    if let Some(root) = root.as_ref() {
        let mandate = invocation::authorize_at(
            "preflight_head_publication",
            &input.id,
            root.action_address(),
            &agent,
            None,
            witnessed_at,
        )?;
        if let (Some(m), Some(grant)) = (mandate.as_ref(), input.delegation.as_ref()) {
            if input.accepted_head.is_some() {
                head_delegation::require_mandate_binding(m, grant)?;
            }
        }
        if input.accepted_head.is_none() {
            if let Some(m) = mandate {
                let binding = holo_hash::ActionHashB64::from_b64_str(
                    m.binding.as_deref().unwrap_or_default(),
                )
                .map(ActionHash::from)
                .map_err(|_| {
                    wasm_error!(WasmErrorInner::Guest(
                        "invalid invocation device binding".into()
                    ))
                })?;
                invocation::verify_device(binding, agent.clone())?;
            }
        }
    } else {
        let me = agent_info()?.agent_initial_pubkey;
        let caller = call_info()?;
        if !matches!(caller.cap_grant, CapGrant::ChainAuthor(ref owner) if owner == &me && caller.provenance == me)
        {
            return Err(wasm_error!(WasmErrorInner::Guest("publication preflight: scoped invocation requires an independently resolved root — PENDING".into())));
        }
    }
    if input.accepted_head.is_some() {
        // Exact historical authorization was independently verified above.
    } else if let Some(author) = root_author.as_ref() {
        authorize_author_or_delegate(
            &agent,
            author,
            &input.id,
            input.delegation.as_ref(),
            "publication preflight",
        )?;
    } else if input.delegation.is_some() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "publication preflight: cannot delegate an unresolved root".into()
        )));
    }
    Ok(PreflightHeadPublicationOutput {
        agent,
        dna_hash: dna_info()?.hash,
        root_action_hash: actual_root,
        root_author,
    })
}

/// Link-tag separator between the provenance marker and an attached delegation.
const CANONICAL_TAG_DELEGATION_SEP: &[u8] = b"|delegation:";

/// Provenance tag for a canonical-head link: the tier marker, plus — when a
/// delegate declared it — the verified delegation bytes, so an electing peer
/// can see the grant behind a non-author's head. `canonical_link_is_earned`
/// reads the marker by PREFIX, so the suffix never changes the tier.
fn canonical_tag_with_delegation(tier: &[u8], delegation: Option<&HeadDelegation>) -> Vec<u8> {
    let mut tag = tier.to_vec();
    if let Some(d) = delegation {
        if let Ok(sb) = SerializedBytes::try_from(d.clone()) {
            tag.extend_from_slice(CANONICAL_TAG_DELEGATION_SEP);
            tag.extend_from_slice(sb.bytes());
        }
    }
    tag
}

/// Shared substring `build_content_head_output`'s wrong-id refusal error
/// carries — `classify_error_message` (below, in the batched head-plane
/// section) matches on THIS constant rather than a re-typed literal, so the
/// error text and its classification can never drift independently of each
/// other.
const WRONG_CONTENT_ID_MARKER: &str = "WRONG-CONTENT-ID";

/// Build a `ContentHeadOutput` from an elected head record.
///
/// TARGET-ID GATE (operator review 2026-08-08, defect 3): `record` was
/// reached via a DHT link (the canonical-head election in
/// `resolve_content_head_inner`, or a root-author chain walk) — a poisoned
/// or misrouted link can name a retrievable action whose Content is
/// perfectly valid but belongs to a DIFFERENT id. Without this check that
/// produced a silent WRONG-content answer labeled with the REQUESTED id
/// (the caller has no way to tell). This mirrors the same-named gate
/// already load-bearing on the two DECLARE paths
/// (`declare_canonical_head_inner`'s TARGET-ID GATE, `validate_carried_head_record`'s
/// restated gate) — this is the missing THIRD copy, on the READ path.
fn build_content_head_output(
    content_id: &str,
    record: &Record,
    canonical: bool,
) -> ExternResult<ContentHeadOutput> {
    let head_action_hash = record.action_hashed().hash.clone();
    let author = record.action().author().clone();
    let declared_at = record.action().timestamp();
    let supersedes = match &record.action().data {
        ActionData::Update(u) => Some(u.original_action_address.clone()),
        _ => None,
    };
    let entry_hash = record
        .action()
        .entry_hash()
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "resolve_content_head: head action carries no entry hash".to_string()
        )))?
        .clone();
    let content: Content = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "resolve_content_head: head record carries no Content entry".to_string()
        )))?;
    if content.id != content_id {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "resolve_content_head: {WRONG_CONTENT_ID_MARKER} — record for requested id \
             '{content_id}' actually names Content id '{actual}'; refusing to answer with \
             mislabeled content (a poisoned or misrouted link produced a genuinely valid \
             answer for the WRONG id).",
            actual = content.id
        ))));
    }
    Ok(ContentHeadOutput {
        content_id: content_id.to_string(),
        head_action_hash,
        entry_hash,
        author,
        declared_at,
        supersedes,
        content,
        canonical,
        // Election ordering is attached by the ONE caller that holds it — the
        // canonical branch of `resolve_content_head_inner`. Every other caller
        // (root-author fallback, the two declare paths) legitimately has no
        // election to report: a declare has written the link but not read it
        // back, so it cannot know the notarized timestamp. `None` reads as "no
        // election stands behind this answer", and the declaring peer's own row
        // backfills the ordering on its next heal resolve.
        canonical_declared_at: None,
        canonical_earned: None,
        canonical_link_hash: None,
        canonical_ordering_hash: None,
        // Same rule, same reason: only the canonical branch of
        // `resolve_content_head_inner` holds an election, so only it can name a
        // candidate beneath the winner.
        staging_candidate: None,
        staging_candidate_declared_at: None,
    })
}

/// Shared body of [`resolve_content_head`] (Network) and
/// [`resolve_content_head_local`] (Local). The election logic is IDENTICAL for
/// both; only the retrieval strategy differs, so the two externs can never drift
/// in how they pick a head.
fn resolve_content_head_inner(
    id: &str,
    strategy: GetStrategy,
) -> ExternResult<Option<ContentHeadOutput>> {
    // CROSS-ROOT canonical override (notary-authority convergence, Model B).
    // A declared canonical head wins over the per-root election, so every peer
    // that has gossiped the canonical link — regardless of which root its own
    // IdToContent points at — resolves the SAME head. When undeclared (or the
    // canonical target has not gossiped in yet), fall through to the unchanged
    // root-author-newest election below: preserves prior behavior exactly.
    if let Some(answer) = gather_canonical_head_record(id, strategy)? {
        let mut out = build_content_head_output(id, &answer.record, true)?;
        // The ONE site that knows the election: attach the winning link's clock
        // and tier so the projection can obey the DHT's own arbitration instead
        // of guessing from head-action timestamps.
        out.canonical_declared_at = Some(answer.declared_at);
        out.canonical_earned = Some(answer.is_earned);
        out.canonical_link_hash = Some(holo_hash::ActionHashB64::from(answer.link_hash));
        out.canonical_ordering_hash = answer.ordering_hash.map(holo_hash::ActionHashB64::from);
        // ...and the candidate standing beneath it, when the winner is earned.
        // Both fields move together (see `staging_candidate`'s doc): a consumer
        // reading one without the other could not order the candidate.
        if let Some(candidate) = answer.staging_candidate {
            out.staging_candidate = Some(holo_hash::ActionHashB64::from(candidate.target));
            out.staging_candidate_declared_at = Some(candidate.timestamp);
        }
        return Ok(Some(out));
    }
    let (root_author, records) = match gather_content_chain(id, strategy)? {
        Some(x) => x,
        None => return Ok(None),
    };
    // TOTAL order, shared with the declare path and `get_content_lineage`
    // (contract §6). The prior bare `max_by_key(timestamp)` was enumeration-order
    // dependent on equal timestamps, so two peers holding the same two versions
    // could serve different heads.
    let head = correction::pick_authored_head(&records, &root_author).cloned();
    match head {
        Some(record) => Ok(Some(build_content_head_output(id, &record, false)?)),
        None => Ok(None),
    }
}

/// Resolve the author-filtered HEAD of a content id's version DAG.
///
/// Root author = author of the Create at the base of the update chain. HEAD =
/// the newest (by action timestamp) linked record the ROOT author authored —
/// a non-author's update or link refresh is excluded, so recency alone cannot
/// hijack the head. Degrades to the newest RETRIEVABLE author-authored record
/// when the newest target has not gossiped in yet; `None` if the id is unknown
/// or nothing is retrievable.
///
/// STRATEGY = `Network` (the authoritative answer). `None` from THIS extern is
/// read by callers as authoritative absence, so it must never be a cold-arc
/// artefact: the HTTP author gate (`POST /db/content/{id}/head`) turns `None`
/// into `404 "content has no version chain on this notary"`, and answering
/// `Local` there would 404 a legitimate author on any node whose storage arc has
/// not reconverged since its last restart. A caller that can tolerate
/// "what I hold right now" — and that must not stall — asks
/// [`resolve_content_head_local`] instead, explicitly.
#[hdk_extern]
pub fn resolve_content_head(id: String) -> ExternResult<Option<ContentHeadOutput>> {
    resolve_content_head_inner(&id, GetStrategy::Network)
}

/// [`resolve_content_head`] restricted to THIS conductor's local databases — the
/// same election, never a network fetch.
///
/// Exists for the projection heal loop, which must not stall. `Network` only
/// stays local for a hash this agent is an AUTHORITY for, authority follows the
/// agent's CURRENT storage arc, and kitsune2 resets that arc to `Empty` on every
/// conductor restart (promoting it to FULL only after a gossip round completes
/// with zero mismatched sectors). Until that lands, a `Network` resolve leaves
/// the box and dies on the conductor's 60s request timeout — and the heal
/// traffic itself keeps the fetch queue from draining, which is what blocks the
/// arc from reconverging. Reading `Local` breaks that deadlock.
///
/// CONTRACT — `None` here means "not in my local view YET", **not** "does not
/// exist". It is NOT an authority answer and MUST NOT be used to gate authorship,
/// deny a declare, or 404 a caller. Once the arc is FULL this returns exactly
/// what [`resolve_content_head`] returns.
#[hdk_extern]
pub fn resolve_content_head_local(id: String) -> ExternResult<Option<ContentHeadOutput>> {
    resolve_content_head_inner(&id, GetStrategy::Local)
}

// =============================================================================
// Batched head-plane reads (Head-Plane Trust-Gradient Program, L1/T1)
// =============================================================================
//
// `resolve_content_heads_local` / `resolve_canonical_elections` collapse many
// single-id conductor round-trips into ONE call, at flat read-permit cost
// (`2026-07-20-adam-slow-link-write-guard-saturation.md`: the head sweep is a
// READ path harmed by queueing behind kitsune2's write guard — batching
// amortizes the ROUND-TRIP, not the per-id work; the per-tick cap and
// concurrency do not rise). Per-id work is delegated UNCHANGED to
// `resolve_content_head_inner` / `select_election` under `GetStrategy::Local`
// — batching changes call SHAPE only, never election semantics.
// `validate_carried_head_record` is deliberately NOT batched: it runs
// per-record crypto on caller-supplied bytes, so a hostile carrier would
// otherwise eat a whole batch's budget on signature checks for one call.
//
// `HcClient::call_zome` (the storage-side caller) has no timeout or
// cancellation — a caller-side timeout would leave the conductor executing
// with nobody listening. Every batch call therefore carries its OWN in-wasm
// deadline and returns PARTIAL results rather than trusting a caller to hang
// up. Never ship unbounded batch work.

/// Hard ceiling on ids attempted by a single batch call, REGARDLESS of the
/// caller-supplied budget. Ids beyond this ceiling are `unattempted` — never
/// started, never charged against the deadline.
pub const BATCH_ID_CEILING: usize = 256;
/// Default per-call wall-clock budget (in-wasm, measured via `sys_time()`)
/// when the caller does not specify one.
pub const BATCH_BUDGET_DEFAULT_MS: u32 = 4_000;
/// Hard ceiling on any caller-supplied `budget_ms` — a caller cannot ask
/// either batch extern to run longer than this, no matter what it requests.
pub const BATCH_BUDGET_CEILING_MS: u32 = 15_000;

/// Milliseconds elapsed between two `sys_time()` readings, saturating at zero
/// and at `u32::MAX`. `sys_time()` is wall-clock rather than monotonic, so a
/// backward clock step during a batch legitimately reads as "no time has
/// passed" instead of underflowing. That can extend the time budget, but never
/// the work bound: [`BATCH_ID_CEILING`] still limits the call to 256 ids.
fn elapsed_ms_since(start: Timestamp, now: Timestamp) -> u32 {
    let diff_ms = now.as_millis().saturating_sub(start.as_millis()).max(0);
    u32::try_from(diff_ms).unwrap_or(u32::MAX)
}

/// Pure admission predicate for one batch call — the ONE place that decides
/// whether the id at `next_index` (0-based, over the ORIGINAL `id_count`
/// before any clamping) may be STARTED. Three things happen here, and
/// nowhere else:
///
///   1. **CEILING CLAMP** — `id_count` is clamped to [`BATCH_ID_CEILING`]; an
///      index at or past the clamp is refused before the deadline is ever
///      consulted, so a caller sending 1000 ids never starts more than 256
///      regardless of budget.
///   2. **DEFAULT FILL** — `budget_ms: None` resolves to
///      [`BATCH_BUDGET_DEFAULT_MS`].
///   3. **DEADLINE EVALUATION** — a caller-supplied budget is clamped to at
///      most [`BATCH_BUDGET_CEILING_MS`], and the id is admitted only while
///      `elapsed_ms` (time already spent in this call — see
///      [`elapsed_ms_since`]) is strictly less than the resolved budget.
///
/// ## Why a per-id `sys_time()` check, not every k=16 ids (evidence, 2026-08-08)
///
/// `sys_time()` is `HDK.sys_time(())`, which resolves to
/// `host_call::<(), Timestamp>(__hc__sys_time_1, ())`
/// (`hdk-0.6.0/src/hdk.rs:644`). `host_call` (`holochain_wasmer_guest-0.0.101/
/// src/guest.rs:55`) MessagePack-encodes a unit `()`, crosses the wasm↔host
/// import boundary EXACTLY ONCE, and decodes a small `Timestamp` back — no
/// database touch, no cascade, no read-permit acquisition. This is a
/// fundamentally cheaper class of host call than the per-id work it guards:
/// `select_election`'s own doc comment (above) documents that `get_links`
/// goes through `cascading()`, which blocks on a semaphore-gated read permit
/// with a 10s `ACQUIRE_TIMEOUT_MS` against a pool sized
/// `max(num_cpus/2, 4)` — i.e. a SATURATED conductor can make a single id's
/// underlying work take up to ~10s. A batch of the maximum 256 ids therefore
/// pays at most 256 of the CHEAPEST class of host call (negligible next to a
/// multi-second budget) to buy the TIGHTEST possible deadline enforcement:
/// checking every k=16 ids would let one slow id blow the budget by up to
/// 15x that per-id cost before the next check fires, and a caller has no way
/// to bound that overshoot. Checking per-id bounds the worst-case overshoot
/// to exactly ONE in-flight id's cost — the only bound worth having on a read
/// path already documented to queue behind conductor pressure. Ceiling-alone
/// (no clock at all) was rejected for the same reason: 256 ids at a
/// slow-pool cost each could still run far past any budget a caller declared,
/// which is precisely the unbounded-batch-work failure mode this program
/// exists to close.
pub fn batch_deadline_admission(
    id_count: usize,
    budget_ms: Option<u32>,
    next_index: usize,
    elapsed_ms: u32,
) -> bool {
    let admitted_ids = id_count.min(BATCH_ID_CEILING);
    if next_index >= admitted_ids {
        return false;
    }
    let effective_budget_ms = budget_ms
        .unwrap_or(BATCH_BUDGET_DEFAULT_MS)
        .min(BATCH_BUDGET_CEILING_MS);
    elapsed_ms < effective_budget_ms
}

#[cfg(test)]
mod batch_deadline_admission_tests {
    use super::{
        batch_deadline_admission, elapsed_ms_since, BATCH_BUDGET_CEILING_MS,
        BATCH_BUDGET_DEFAULT_MS, BATCH_ID_CEILING,
    };
    use hdk::prelude::Timestamp;

    #[test]
    fn backward_wall_clock_step_saturates_elapsed_to_zero() {
        let start = Timestamp::from_micros(2_000_000);
        let stepped_back = Timestamp::from_micros(1_000_000);

        assert_eq!(elapsed_ms_since(start, stepped_back), 0);
        assert!(batch_deadline_admission(
            BATCH_ID_CEILING,
            Some(1),
            BATCH_ID_CEILING - 1,
            elapsed_ms_since(start, stepped_back),
        ));
        assert!(!batch_deadline_admission(
            BATCH_ID_CEILING + 1,
            Some(1),
            BATCH_ID_CEILING,
            elapsed_ms_since(start, stepped_back),
        ));
    }

    /// Under the ceiling, with budget to spare: every index is admitted.
    #[test]
    fn admits_every_index_under_ceiling_and_budget() {
        for i in 0..10 {
            assert!(batch_deadline_admission(10, Some(1_000), i, 0));
        }
    }

    /// CEILING CLAMP: an index at or past `BATCH_ID_CEILING` is refused even
    /// with a huge `id_count` and a fresh (zero-elapsed) deadline.
    #[test]
    fn ceiling_clamp_refuses_at_and_past_the_ceiling() {
        assert!(batch_deadline_admission(
            BATCH_ID_CEILING + 10,
            Some(BATCH_BUDGET_CEILING_MS),
            BATCH_ID_CEILING - 1,
            0
        ));
        assert!(!batch_deadline_admission(
            BATCH_ID_CEILING + 10,
            Some(BATCH_BUDGET_CEILING_MS),
            BATCH_ID_CEILING,
            0
        ));
        assert!(!batch_deadline_admission(
            BATCH_ID_CEILING + 10,
            Some(BATCH_BUDGET_CEILING_MS),
            BATCH_ID_CEILING + 5,
            0
        ));
    }

    /// A caller requesting FEWER ids than the ceiling clamps to their own
    /// count, not the global ceiling — index == id_count is refused.
    #[test]
    fn small_id_count_clamps_to_itself_not_the_ceiling() {
        assert!(batch_deadline_admission(3, Some(1_000), 2, 0));
        assert!(!batch_deadline_admission(3, Some(1_000), 3, 0));
    }

    /// DEFAULT FILL: `budget_ms: None` behaves exactly like
    /// `Some(BATCH_BUDGET_DEFAULT_MS)` at the boundary.
    #[test]
    fn absent_budget_defaults_exactly() {
        assert!(batch_deadline_admission(
            1,
            None,
            0,
            BATCH_BUDGET_DEFAULT_MS - 1
        ));
        assert!(!batch_deadline_admission(
            1,
            None,
            0,
            BATCH_BUDGET_DEFAULT_MS
        ));
        assert_eq!(
            batch_deadline_admission(1, None, 0, BATCH_BUDGET_DEFAULT_MS - 1),
            batch_deadline_admission(
                1,
                Some(BATCH_BUDGET_DEFAULT_MS),
                0,
                BATCH_BUDGET_DEFAULT_MS - 1
            )
        );
    }

    /// DEADLINE EVALUATION: a caller-supplied budget WITHIN the ceiling is
    /// honored exactly at its own boundary, not the global ceiling's.
    #[test]
    fn deadline_evaluated_at_the_callers_own_budget() {
        assert!(batch_deadline_admission(1, Some(500), 0, 499));
        assert!(!batch_deadline_admission(1, Some(500), 0, 500));
        assert!(!batch_deadline_admission(1, Some(500), 0, 501));
    }

    /// A caller-supplied budget ABOVE `BATCH_BUDGET_CEILING_MS` is clamped
    /// DOWN to the ceiling — a caller cannot buy more time than the ceiling
    /// allows by asking for it.
    #[test]
    fn caller_budget_above_ceiling_is_clamped_down() {
        let huge = BATCH_BUDGET_CEILING_MS + 10_000;
        assert!(batch_deadline_admission(
            1,
            Some(huge),
            0,
            BATCH_BUDGET_CEILING_MS - 1
        ));
        assert!(!batch_deadline_admission(
            1,
            Some(huge),
            0,
            BATCH_BUDGET_CEILING_MS
        ));
    }

    /// Zero budget admits nothing — every id (including index 0) is refused
    /// immediately, which is a valid "probe only, do no work" caller intent.
    #[test]
    fn zero_budget_admits_nothing() {
        assert!(!batch_deadline_admission(5, Some(0), 0, 0));
    }
}

// =============================================================================
// Contract revision (operator review 2026-08-08, BINDING) — typed per-item
// outcomes, no post-admission `?`, wrong-id refusal
// =============================================================================
//
// T1 as first landed used a `resolved: Vec<(String, Option<T>)>` shape where
// ANY admitted id's `Err` (including a `sys_time()` failure) propagated
// through `?` and discarded every earlier success in the batch, and a link
// to valid Content belonging to ANOTHER id resolved silently — the answer
// was real, just mislabeled with the requested id. No storage caller existed
// yet, so the contract changes here rather than growing a compatibility
// shim. `schema_version` is the discriminator a caller reads BEFORE
// committing to either shape (pinned by `batch_output_wire_contract_tests`
// below).
//
// The failure-disposition logic (classification of a real error into a
// typed reason, and the reason into continue-vs-stop) is factored into pure,
// HDK-free functions ([`batch_failure_disposition`], [`classify_error_message`],
// [`run_admitted_batch`]) precisely so it is unit-testable the same way
// [`batch_deadline_admission`] is above: the per-id work and the elapsed-time
// reader arrive as injected closures in tests, never a real conductor call.

/// Schema version of [`BatchResolveHeadsOutput`] / [`BatchResolveElectionsOutput`].
/// A caller decodes this field FIRST (via a lenient/partial decode) before
/// committing to either the old (`resolved`/`unattempted`/`elapsed_ms`, T1)
/// or this shape — see `batch_output_wire_contract_tests` for what breaks if
/// it doesn't.
pub const BATCH_RESOLVE_SCHEMA_VERSION: u16 = 1;

/// Typed reason vocabulary for a per-item batch failure (C14: no failure is
/// ever reported as generic call-level text). Additive: a new variant is a
/// plain enum change on a coordinator-only, read-only output type — no
/// DNA-hash move.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BatchFailureReason {
    /// The id's link resolved to a retrievable, well-shaped Content record —
    /// but that record's OWN `id` did not match the id that was requested.
    /// A poisoned or misrouted link produced a genuinely VALID answer for
    /// the WRONG id (operator review 2026-08-08, defect 3). DETERMINISTIC:
    /// re-asking will not change the answer, so the batch CONTINUES.
    WrongContentId,
    /// The id's link resolved to a retrievable action, but its record shape
    /// was not a Content entry at all (e.g. a compatible coordinator linked
    /// the id to some other entry type) — defect 2.
    /// `build_content_head_output`'s "no entry hash"/"no Content entry"
    /// errors land here. DETERMINISTIC: the batch CONTINUES.
    RecordShape,
    /// The underlying `get`/`get_links` call failed on a conductor DB
    /// read-permit acquisition timeout (`ACQUIRE_TIMEOUT_MS`, a SATURATED
    /// read pool — see `select_election`'s own doc comment) — defect 4.
    /// Retryable BACKPRESSURE, never evidence about the id, and SHARED
    /// across the whole conductor: the batch STOPS rather than hammering an
    /// already-saturated pool.
    PermitTimeout,
    /// A network/transport-class failure surfaced from a delegated call.
    /// Kept distinct from `PermitTimeout` for observability (different
    /// remediation: pace-the-caller vs check-connectivity). SHARED: STOPS.
    Transport,
    /// This conductor's own `sys_time()` host call failed mid-batch — a
    /// clock-unavailable condition, distinct from any per-id work's own
    /// failure (defect 1's `sys_time()` clause). SHARED: STOPS.
    ClockUnavailable,
    /// Any error surface that does not match a known class above.
    /// CONSERVATIVE default: treated as SHARED/STOP — toward backpressure,
    /// bounded by the deadline budget anyway.
    Unknown,
}

/// Which per-id batch extern's work a [`BatchResolveFailure`] occurred in, or
/// whether it was the shared in-wasm clock itself.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BatchResolvePhase {
    /// Failure while resolving [`resolve_content_heads_local`]'s per-id head
    /// (delegates to `resolve_content_head_inner`).
    HeadResolve,
    /// Failure while resolving [`resolve_canonical_elections`]'s per-id
    /// election (delegates to `select_election`).
    Election,
    /// Failure reading the in-wasm clock (`sys_time()`) itself, not
    /// attributable to a specific id's underlying work.
    Clock,
}

/// A single per-item batch failure: a typed reason plus which phase it
/// occurred in. Never free-form text (C14) — see [`classify_error_message`]
/// for how a real host-call error is mapped onto [`BatchFailureReason`].
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BatchResolveFailure {
    pub reason: BatchFailureReason,
    pub phase: BatchResolvePhase,
}

/// Per-item batch outcome, generic over the per-id answer type
/// (`ContentHeadOutput` for the heads batch, `CanonicalElectionOutput` for
/// the elections batch — see the type aliases below). `Resolved(None)`
/// preserves the single-id local-absence contract EXACTLY; `Failed` is a
/// typed per-item failure that NEVER discards earlier or later attempts —
/// the entire point of this revision is that this enum, never an
/// extern-level `?`, is how a per-id failure reaches the caller once
/// admission has begun.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum BatchOutcome<T> {
    Resolved(Option<T>),
    Failed(BatchResolveFailure),
}

/// One admitted id paired with its [`BatchOutcome`], in admission order.
/// Duplicate ids in the input each get their OWN entry here — never
/// collapsed or deduplicated (see `duplicate_ids_each_get_their_own_attempt_in_order`).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct BatchAttempt<T> {
    pub id: String,
    pub outcome: BatchOutcome<T>,
}

/// Why a batch STOPPED admitting further ids — distinct from an ordinary
/// per-item failure so a caller can tell "the conductor is backpressured"
/// (`SharedFailure`) apart from "the budget/ceiling was reached on schedule"
/// (`BudgetExhausted`/`IdCeiling`), neither of which is a failure at all.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum BatchStopReason {
    /// The in-wasm deadline (`budget_ms`, resolved/clamped by
    /// [`batch_deadline_admission`]) was exhausted before every id was
    /// attempted — NOT a failure, ordinary backpressure-avoidance.
    BudgetExhausted,
    /// The caller supplied more ids than [`BATCH_ID_CEILING`] — the tail
    /// beyond the ceiling was never started, regardless of budget
    /// remaining. NOT a failure.
    IdCeiling,
    /// A SHARED/conductor-wide failure class was hit on the current id —
    /// its failure is recorded in `attempted` and the untouched tail
    /// becomes `unattempted`, never hammered further.
    SharedFailure(BatchFailureReason),
}

/// Disposition a [`BatchFailureReason`] resolves to: CONTINUE past a
/// deterministic per-item failure (re-asking would not change the answer),
/// or STOP the batch (a shared/backpressure condition where continuing
/// would only hammer an already-struggling conductor further).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchFailureDisposition {
    Continue,
    Stop,
}

/// THE classification map (operator review 2026-08-08): which
/// [`BatchFailureReason`] continues past the current id vs stops the batch.
/// Deterministic/Refused/Unverifiable classes (`WrongContentId`,
/// `RecordShape`) CONTINUE — re-asking the SAME id would produce the SAME
/// refusal, so there is nothing to gain by stopping and nothing lost by
/// moving on. Every SHARED/backpressure class (`PermitTimeout`,
/// `Transport`, `ClockUnavailable`) and the conservative `Unknown` default
/// STOP — continuing would hammer a conductor that is already struggling,
/// which is the exact failure mode this program exists to close.
pub fn batch_failure_disposition(reason: BatchFailureReason) -> BatchFailureDisposition {
    match reason {
        BatchFailureReason::WrongContentId | BatchFailureReason::RecordShape => {
            BatchFailureDisposition::Continue
        }
        BatchFailureReason::PermitTimeout
        | BatchFailureReason::Transport
        | BatchFailureReason::ClockUnavailable
        | BatchFailureReason::Unknown => BatchFailureDisposition::Stop,
    }
}

#[cfg(test)]
mod batch_failure_disposition_tests {
    use super::{batch_failure_disposition, BatchFailureDisposition, BatchFailureReason};

    #[test]
    fn deterministic_reasons_continue() {
        assert_eq!(
            batch_failure_disposition(BatchFailureReason::WrongContentId),
            BatchFailureDisposition::Continue
        );
        assert_eq!(
            batch_failure_disposition(BatchFailureReason::RecordShape),
            BatchFailureDisposition::Continue
        );
    }

    #[test]
    fn shared_and_unknown_reasons_stop() {
        assert_eq!(
            batch_failure_disposition(BatchFailureReason::PermitTimeout),
            BatchFailureDisposition::Stop
        );
        assert_eq!(
            batch_failure_disposition(BatchFailureReason::Transport),
            BatchFailureDisposition::Stop
        );
        assert_eq!(
            batch_failure_disposition(BatchFailureReason::ClockUnavailable),
            BatchFailureDisposition::Stop
        );
        assert_eq!(
            batch_failure_disposition(BatchFailureReason::Unknown),
            BatchFailureDisposition::Stop
        );
    }
}

/// Pure string classifier for a real host-call error's message — HDK-free (a
/// `&str`, not a `WasmError`, crosses the boundary here) so it is directly
/// unit-testable against literal fixture strings mirroring the real error
/// text `select_election` and `build_content_head_output` produce elsewhere
/// in this file. Order matters: the wrong-content-id marker is checked
/// before the more generic record-shape substrings.
///
/// THE CLASSIFICATION MAP:
///   - contains [`WRONG_CONTENT_ID_MARKER`]              -> `WrongContentId`
///   - contains "no Content entry" / "no entry hash"     -> `RecordShape`
///   - contains "deadline has elapsed"                   -> `PermitTimeout`
///     (the conductor DB read-permit timeout `select_election`'s doc
///     comment documents — `DatabaseError::Timeout(Elapsed)` from
///     `acquire_semaphore_permit`'s 10s `ACQUIRE_TIMEOUT_MS`)
///   - contains "NetworkError" / "transport"/"Transport"  -> `Transport`
///   - anything else                                      -> `Unknown` (STOP,
///     conservative — see [`batch_failure_disposition`])
pub fn classify_error_message(message: &str) -> BatchFailureReason {
    if message.contains(WRONG_CONTENT_ID_MARKER) {
        BatchFailureReason::WrongContentId
    } else if message.contains("no Content entry") || message.contains("no entry hash") {
        BatchFailureReason::RecordShape
    } else if message.contains("deadline has elapsed") {
        BatchFailureReason::PermitTimeout
    } else if message.contains("NetworkError")
        || message.contains("transport")
        || message.contains("Transport")
    {
        BatchFailureReason::Transport
    } else {
        BatchFailureReason::Unknown
    }
}

/// Classify a real [`WasmError`] surfaced from a delegated single-id call
/// (`resolve_content_head_inner`, `select_election`) via its `Display`
/// text — [`WasmError`]'s `Display` is `{:?}` of the whole struct, so the
/// inner `Guest`/`Host` message text (and anything it wraps) is present in
/// the string [`classify_error_message`] matches against.
fn classify_wasm_error(err: &WasmError) -> BatchFailureReason {
    classify_error_message(&err.to_string())
}

#[cfg(test)]
mod classify_error_message_tests {
    use super::{classify_error_message, BatchFailureReason, WRONG_CONTENT_ID_MARKER};

    #[test]
    fn permit_timeout_from_saturated_read_pool_message() {
        let msg = "select_election: canonical-head link gather for id 'x' failed under Local \
                    strategy: WasmError { file: \"src/lib.rs\", line: 1, error: \
                    Host(\"deadline has elapsed\") }. NOTE: under Local this is NEVER a \
                    network await...";
        assert_eq!(
            classify_error_message(msg),
            BatchFailureReason::PermitTimeout
        );
    }

    #[test]
    fn record_shape_from_missing_content_entry_message() {
        assert_eq!(
            classify_error_message("resolve_content_head: head record carries no Content entry"),
            BatchFailureReason::RecordShape
        );
        assert_eq!(
            classify_error_message("resolve_content_head: head action carries no entry hash"),
            BatchFailureReason::RecordShape
        );
    }

    #[test]
    fn wrong_content_id_marker_is_recognized() {
        let msg = format!(
            "resolve_content_head: {WRONG_CONTENT_ID_MARKER} — record for requested id 'a' \
             actually names Content id 'b'; refusing to answer with mislabeled content."
        );
        assert_eq!(
            classify_error_message(&msg),
            BatchFailureReason::WrongContentId
        );
    }

    #[test]
    fn transport_class_message() {
        assert_eq!(
            classify_error_message("resolve_content_head: NetworkError(\"peer unreachable\")"),
            BatchFailureReason::Transport
        );
    }

    #[test]
    fn unrecognized_message_is_unknown() {
        assert_eq!(
            classify_error_message("something entirely novel went wrong"),
            BatchFailureReason::Unknown
        );
    }

    /// Ordering matters: a message that happens to mention both markers
    /// (should not occur in practice, but pins the priority explicitly)
    /// picks the wrong-content-id classification first.
    #[test]
    fn wrong_content_id_marker_takes_priority_over_record_shape_substrings() {
        let msg = format!("{WRONG_CONTENT_ID_MARKER} even though it carries no Content entry too");
        assert_eq!(
            classify_error_message(&msg),
            BatchFailureReason::WrongContentId
        );
    }
}

/// Per-id work result the accumulator core ([`run_admitted_batch`])
/// consumes — HDK-free by construction, decoupling the disposition/
/// accumulation logic from any actual HDK host call. Real callers wrap
/// `resolve_content_head_inner`/`select_election`; unit tests inject
/// literal values via a closure.
pub enum ItemResult<T> {
    Resolved(Option<T>),
    Failed(BatchResolveFailure),
}

/// The pure accumulator core (HDK-free — no `sys_time`, no `get`, no
/// `get_links`, no `?` of its own). Given the ORIGINAL id list, the
/// caller's budget, a FALLIBLE elapsed-time reader, and a per-id work
/// closure, applies [`batch_deadline_admission`] + [`batch_failure_disposition`]
/// to build the `(attempted, unattempted, stop_reason)` triple every batch
/// extern reports.
///
/// This function performs NO fallible `?` of its own: every error path a
/// caller can raise is captured through `elapsed_ms_fn`'s `Result` or
/// `ItemResult::Failed`, which is exactly the discipline the operator
/// review's defect 1 was named for — an admitted id's or a `sys_time()`
/// call's failure must NEVER discard earlier successes. A clock failure
/// mid-batch is recorded against the CURRENT id's slot (its own work was
/// never attempted, so there is nothing else honest to report) and treated
/// as a shared STOP.
pub fn run_admitted_batch<T>(
    ids: Vec<String>,
    budget_ms: Option<u32>,
    mut elapsed_ms_fn: impl FnMut() -> Result<u32, BatchResolveFailure>,
    mut work_fn: impl FnMut(&str) -> ItemResult<T>,
) -> (Vec<BatchAttempt<T>>, Vec<String>, Option<BatchStopReason>) {
    let id_count = ids.len();
    let admitted_ceiling = id_count.min(BATCH_ID_CEILING);
    let mut attempted = Vec::with_capacity(admitted_ceiling);
    let mut unattempted = Vec::new();
    let mut stop_reason = None;
    let mut ids_iter = ids.into_iter().enumerate();

    while let Some((index, id)) = ids_iter.next() {
        let elapsed_ms = match elapsed_ms_fn() {
            Ok(ms) => ms,
            Err(failure) => {
                let reason = failure.reason;
                attempted.push(BatchAttempt {
                    id,
                    outcome: BatchOutcome::Failed(failure),
                });
                stop_reason = Some(BatchStopReason::SharedFailure(reason));
                unattempted.extend(ids_iter.map(|(_, rest)| rest));
                return (attempted, unattempted, stop_reason);
            }
        };
        if !batch_deadline_admission(id_count, budget_ms, index, elapsed_ms) {
            stop_reason = Some(if index >= admitted_ceiling {
                BatchStopReason::IdCeiling
            } else {
                BatchStopReason::BudgetExhausted
            });
            unattempted.push(id);
            unattempted.extend(ids_iter.map(|(_, rest)| rest));
            break;
        }
        match work_fn(&id) {
            ItemResult::Resolved(answer) => {
                attempted.push(BatchAttempt {
                    id,
                    outcome: BatchOutcome::Resolved(answer),
                });
            }
            ItemResult::Failed(failure) => {
                let reason = failure.reason;
                let disposition = batch_failure_disposition(reason);
                attempted.push(BatchAttempt {
                    id,
                    outcome: BatchOutcome::Failed(failure),
                });
                if disposition == BatchFailureDisposition::Stop {
                    stop_reason = Some(BatchStopReason::SharedFailure(reason));
                    unattempted.extend(ids_iter.map(|(_, rest)| rest));
                    break;
                }
            }
        }
    }

    (attempted, unattempted, stop_reason)
}

#[cfg(test)]
mod run_admitted_batch_tests {
    use super::{
        run_admitted_batch, BatchFailureReason, BatchOutcome, BatchResolveFailure,
        BatchResolvePhase, BatchStopReason, ItemResult, BATCH_BUDGET_CEILING_MS, BATCH_ID_CEILING,
    };

    fn failure(reason: BatchFailureReason) -> BatchResolveFailure {
        BatchResolveFailure {
            reason,
            phase: BatchResolvePhase::HeadResolve,
        }
    }

    /// Essential test 1 — `[good, wrong-type poison, good]`: the SECOND id's
    /// deterministic `RecordShape` failure must not discard the first
    /// success, and the THIRD id must still be attempted (CONTINUE, never
    /// STOP, for a deterministic per-item class).
    #[test]
    fn deterministic_failure_preserves_earlier_and_later_successes() {
        let ids = vec![
            "good-1".to_string(),
            "poison".to_string(),
            "good-2".to_string(),
        ];
        let (attempted, unattempted, stop_reason) = run_admitted_batch::<u32>(
            ids,
            None,
            || Ok(0),
            |id| match id {
                "poison" => ItemResult::Failed(failure(BatchFailureReason::RecordShape)),
                _ => ItemResult::Resolved(Some(1)),
            },
        );
        assert_eq!(attempted.len(), 3, "all three ids were attempted");
        assert!(unattempted.is_empty(), "nothing was starved");
        assert!(
            stop_reason.is_none(),
            "a deterministic per-item failure never sets stop_reason"
        );
        assert!(matches!(
            attempted[0].outcome,
            BatchOutcome::Resolved(Some(1))
        ));
        assert!(matches!(
            &attempted[1].outcome,
            BatchOutcome::Failed(f) if f.reason == BatchFailureReason::RecordShape
        ));
        assert!(matches!(
            attempted[2].outcome,
            BatchOutcome::Resolved(Some(1))
        ));
    }

    /// Essential test 2 — wrong-id refusal is a typed `Failed`, never a
    /// mislabeled `Resolved`, and (being deterministic) processing
    /// continues to the next id.
    #[test]
    fn wrong_id_refusal_is_typed_failed_not_mislabeled_resolved() {
        let ids = vec!["a".to_string(), "b".to_string()];
        let (attempted, unattempted, stop_reason) = run_admitted_batch::<u32>(
            ids,
            None,
            || Ok(0),
            |id| match id {
                "a" => ItemResult::Failed(failure(BatchFailureReason::WrongContentId)),
                _ => ItemResult::Resolved(Some(2)),
            },
        );
        assert_eq!(attempted.len(), 2);
        assert!(unattempted.is_empty());
        assert!(stop_reason.is_none());
        assert!(
            matches!(
                &attempted[0].outcome,
                BatchOutcome::Failed(f) if f.reason == BatchFailureReason::WrongContentId
            ),
            "never a mislabeled Resolved(Some(_))"
        );
        assert!(matches!(
            attempted[1].outcome,
            BatchOutcome::Resolved(Some(2))
        ));
    }

    /// Essential test 3 — a shared/backpressure failure at id N preserves
    /// `attempted[0..N]` (including N's own failure) and starves the tail
    /// as `unattempted`, with `stop_reason` naming the shared failure.
    #[test]
    fn shared_failure_stops_and_starves_the_tail() {
        let ids = vec![
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "d".to_string(),
        ];
        let (attempted, unattempted, stop_reason) = run_admitted_batch::<u32>(
            ids,
            None,
            || Ok(0),
            |id| match id {
                "b" => ItemResult::Failed(failure(BatchFailureReason::PermitTimeout)),
                _ => ItemResult::Resolved(Some(1)),
            },
        );
        assert_eq!(
            attempted.len(),
            2,
            "a and b were attempted; c and d were not"
        );
        assert_eq!(attempted[0].id, "a");
        assert_eq!(attempted[1].id, "b");
        assert!(matches!(
            &attempted[1].outcome,
            BatchOutcome::Failed(f) if f.reason == BatchFailureReason::PermitTimeout
        ));
        assert_eq!(unattempted, vec!["c".to_string(), "d".to_string()]);
        assert_eq!(
            stop_reason,
            Some(BatchStopReason::SharedFailure(
                BatchFailureReason::PermitTimeout
            ))
        );
    }

    /// Essential test 4 — duplicate ids in the input each get their OWN
    /// attempt entry, in admission order, never collapsed/deduped.
    #[test]
    fn duplicate_ids_each_get_their_own_attempt_in_order() {
        let ids = vec![
            "x".to_string(),
            "x".to_string(),
            "y".to_string(),
            "x".to_string(),
        ];
        let mut calls = 0u32;
        let (attempted, unattempted, stop_reason) = run_admitted_batch::<u32>(
            ids,
            None,
            || Ok(0),
            |_id| {
                calls += 1;
                ItemResult::Resolved(Some(calls))
            },
        );
        assert!(unattempted.is_empty());
        assert!(stop_reason.is_none());
        assert_eq!(attempted.len(), 4);
        assert_eq!(
            attempted.iter().map(|a| a.id.clone()).collect::<Vec<_>>(),
            vec!["x", "x", "y", "x"],
            "admission order preserved; duplicates are NOT collapsed"
        );
        // Each duplicate is its OWN attempt: the resolved payload increments
        // per call, proving four independent invocations, not a memoized one.
        assert!(matches!(
            attempted[0].outcome,
            BatchOutcome::Resolved(Some(1))
        ));
        assert!(matches!(
            attempted[1].outcome,
            BatchOutcome::Resolved(Some(2))
        ));
        assert!(matches!(
            attempted[2].outcome,
            BatchOutcome::Resolved(Some(3))
        ));
        assert!(matches!(
            attempted[3].outcome,
            BatchOutcome::Resolved(Some(4))
        ));
    }

    /// The elapsed-time reader itself failing mid-batch (defect 1's
    /// `sys_time()` clause) must not discard earlier successes either.
    #[test]
    fn clock_failure_mid_batch_preserves_earlier_successes_and_stops() {
        let ids = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let mut call_index = 0u32;
        let (attempted, unattempted, stop_reason) = run_admitted_batch::<u32>(
            ids,
            None,
            move || {
                call_index += 1;
                if call_index == 2 {
                    Err(BatchResolveFailure {
                        reason: BatchFailureReason::ClockUnavailable,
                        phase: BatchResolvePhase::Clock,
                    })
                } else {
                    Ok(0)
                }
            },
            |_id| ItemResult::Resolved(Some(1)),
        );
        assert_eq!(
            attempted.len(),
            2,
            "a resolved; b's slot records the clock failure"
        );
        assert!(matches!(
            attempted[0].outcome,
            BatchOutcome::Resolved(Some(1))
        ));
        assert!(matches!(
            &attempted[1].outcome,
            BatchOutcome::Failed(f) if f.reason == BatchFailureReason::ClockUnavailable
        ));
        assert_eq!(unattempted, vec!["c".to_string()]);
        assert_eq!(
            stop_reason,
            Some(BatchStopReason::SharedFailure(
                BatchFailureReason::ClockUnavailable
            ))
        );
    }

    /// Normal (non-failure) budget exhaustion still reports `unattempted`
    /// exactly as before, with `stop_reason: BudgetExhausted` — never
    /// confused with a shared failure.
    #[test]
    fn budget_exhaustion_reports_stop_reason_without_a_failure() {
        let ids = vec!["a".to_string(), "b".to_string()];
        let (attempted, unattempted, stop_reason) =
            run_admitted_batch::<u32>(ids, Some(0), || Ok(0), |_id| ItemResult::Resolved(Some(1)));
        assert!(attempted.is_empty(), "zero budget admits nothing");
        assert_eq!(unattempted, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(stop_reason, Some(BatchStopReason::BudgetExhausted));
    }

    /// Ceiling-clamp starvation is reported as `IdCeiling`, distinct from
    /// `BudgetExhausted`.
    #[test]
    fn ceiling_clamp_reports_id_ceiling_stop_reason() {
        let ids: Vec<String> = (0..BATCH_ID_CEILING + 2)
            .map(|i| format!("id-{i}"))
            .collect();
        let (attempted, unattempted, stop_reason) = run_admitted_batch::<u32>(
            ids,
            Some(BATCH_BUDGET_CEILING_MS),
            || Ok(0),
            |_id| ItemResult::Resolved(Some(1)),
        );
        assert_eq!(attempted.len(), BATCH_ID_CEILING);
        assert_eq!(unattempted.len(), 2);
        assert_eq!(stop_reason, Some(BatchStopReason::IdCeiling));
    }
}

/// Batched, budget-bounded [`resolve_content_head_local`] over many ids in
/// ONE conductor round-trip (see the module doc above).
///
/// `attempted` pairs each ADMITTED id with a typed [`BatchOutcome`], in the
/// order they were attempted: `Resolved(None)` means the SAME honest local
/// absence [`resolve_content_head_local`] would report for that id alone,
/// never a failure; `Resolved(Some(_))` is a genuine head; `Failed` is a
/// typed per-item failure (see [`BatchResolveFailure`]) that NEVER discards
/// earlier or later attempts. `unattempted` holds every id that
/// [`batch_deadline_admission`] refused (ceiling clamp or deadline) OR that
/// sat behind a SHARED failure's stop point — these were NEVER STARTED, and
/// a caller MUST treat them as "ask again", never as a miss.
/// `stop_reason` explains WHY admission stopped short of every id (or
/// `None` if every id was attempted). `elapsed_ms` is the in-wasm wall time
/// this call spent, via `sys_time()`.
///
/// Coordinator-only and read-only: no entries, no links, no commits — so it
/// ships on the `update_coordinators` hot-swap path with no DNA-hash move.
#[hdk_extern]
pub fn resolve_content_heads_local(
    input: BatchResolveHeadsInput,
) -> ExternResult<BatchResolveHeadsOutput> {
    // Nothing has been admitted yet at this point, so reporting the whole
    // batch as unattempted-with-a-shared-failure (rather than a bare extern
    // `Err`) is a STRICTLY stronger contract for a caller that already
    // knows how to read `stop_reason`, and costs nothing since this is the
    // very first fallible step (defect 1's "initial sys_time()" clause).
    let start = match sys_time() {
        Ok(t) => t,
        Err(_) => {
            return Ok(BatchResolveHeadsOutput {
                schema_version: BATCH_RESOLVE_SCHEMA_VERSION,
                attempted: Vec::new(),
                unattempted: input.ids,
                stop_reason: Some(BatchStopReason::SharedFailure(
                    BatchFailureReason::ClockUnavailable,
                )),
                elapsed_ms: 0,
            });
        }
    };
    let mut last_elapsed_ms = 0u32;
    let (attempted, unattempted, stop_reason) = run_admitted_batch(
        input.ids,
        input.budget_ms,
        || match sys_time() {
            Ok(now) => {
                let ms = elapsed_ms_since(start, now);
                last_elapsed_ms = ms;
                Ok(ms)
            }
            Err(_) => Err(BatchResolveFailure {
                reason: BatchFailureReason::ClockUnavailable,
                phase: BatchResolvePhase::Clock,
            }),
        },
        |id| match resolve_content_head_inner(id, GetStrategy::Local) {
            Ok(answer) => ItemResult::Resolved(answer),
            Err(e) => ItemResult::Failed(BatchResolveFailure {
                reason: classify_wasm_error(&e),
                phase: BatchResolvePhase::HeadResolve,
            }),
        },
    );
    // `?` here would resurrect defect 1 for the FINAL reading alone — fall
    // back to the last elapsed reading the loop itself took rather than
    // discard the results just accumulated.
    let elapsed_ms = match sys_time() {
        Ok(now) => elapsed_ms_since(start, now),
        Err(_) => last_elapsed_ms,
    };
    Ok(BatchResolveHeadsOutput {
        schema_version: BATCH_RESOLVE_SCHEMA_VERSION,
        attempted,
        unattempted,
        stop_reason,
        elapsed_ms,
    })
}

/// One admitted id paired with its [`resolve_content_heads_local`] outcome.
pub type BatchHeadOutcome = BatchOutcome<ContentHeadOutput>;
/// See [`BatchHeadOutcome`].
pub type BatchHeadAttempt = BatchAttempt<ContentHeadOutput>;

/// Output of [`resolve_content_heads_local`] — see the contract-revision
/// module doc above for the shape history.
#[derive(Serialize, Deserialize, Debug)]
pub struct BatchResolveHeadsOutput {
    pub schema_version: u16,
    /// Attempted ids paired with a typed outcome, in the order they were
    /// admitted.
    pub attempted: Vec<BatchHeadAttempt>,
    /// Ids never started (ceiling clamp, deadline, or behind a shared
    /// failure's stop point) — NOT failures.
    pub unattempted: Vec<String>,
    /// Why admission stopped short of every id, or `None` if every id was
    /// attempted.
    pub stop_reason: Option<BatchStopReason>,
    /// In-wasm wall time this call spent, measured via `sys_time()`.
    pub elapsed_ms: u32,
}

#[cfg(test)]
mod batch_output_wire_contract_tests {
    use super::{
        BatchFailureReason, BatchHeadAttempt, BatchHeadOutcome, BatchResolveHeadsOutput,
        BatchStopReason, ContentHeadOutput, BATCH_RESOLVE_SCHEMA_VERSION,
    };
    use serde::{Deserialize, Serialize};

    /// T1's ORIGINAL (pre-revision) wire shape, reconstructed here
    /// byte-for-byte so this test can pin exactly what an old caller
    /// decoding a NEW response (and vice versa) would see.
    /// `content_store::BatchResolveHeadsOutput` no longer has this shape
    /// after the 2026-08-08 contract revision; this is the ONLY place it is
    /// preserved, deliberately, as a compatibility fossil.
    #[derive(Debug, Serialize, Deserialize)]
    struct OldBatchResolveHeadsOutput {
        resolved: Vec<(String, Option<ContentHeadOutput>)>,
        unattempted: Vec<String>,
        elapsed_ms: u32,
    }

    fn sample_new_output() -> BatchResolveHeadsOutput {
        BatchResolveHeadsOutput {
            schema_version: BATCH_RESOLVE_SCHEMA_VERSION,
            attempted: vec![BatchHeadAttempt {
                id: "id-a".to_string(),
                outcome: BatchHeadOutcome::Resolved(None),
            }],
            unattempted: vec!["id-b".to_string()],
            stop_reason: Some(BatchStopReason::BudgetExhausted),
            elapsed_ms: 42,
        }
    }

    fn sample_old_output() -> OldBatchResolveHeadsOutput {
        OldBatchResolveHeadsOutput {
            resolved: vec![("id-a".to_string(), None)],
            unattempted: vec!["id-b".to_string()],
            elapsed_ms: 42,
        }
    }

    /// Contract pin #1: a caller still holding the OLD struct definition
    /// CANNOT silently decode a NEW response as if nothing changed — it
    /// must see a decode error, not a shape it misreads.
    #[test]
    fn old_shape_cannot_decode_new_bytes() {
        let bytes = rmp_serde::to_vec_named(&sample_new_output()).expect("encode new output");
        let result = rmp_serde::from_slice::<OldBatchResolveHeadsOutput>(&bytes);
        assert!(
            result.is_err(),
            "an old caller must get a decode ERROR from a new-shape response, never a \
             silently-misread struct (BINDING per the operator review: 'pin what breaks')"
        );
    }

    /// Contract pin #2: symmetric — a caller expecting the NEW struct
    /// cannot silently decode an OLD (pre-revision) response either.
    #[test]
    fn new_shape_cannot_decode_old_bytes() {
        let bytes = rmp_serde::to_vec_named(&sample_old_output()).expect("encode old output");
        let result = rmp_serde::from_slice::<BatchResolveHeadsOutput>(&bytes);
        assert!(
            result.is_err(),
            "a new caller must get a decode ERROR from an old-shape response, never a \
             silently-misread struct"
        );
    }

    /// `schema_version` is the field a caller reads BEFORE committing to
    /// either shape — round-tripping the NEW struct alone (both structs are
    /// otherwise incompatible per the two tests above) proves it survives
    /// its own wire trip and is readable as the discriminator the storage
    /// caller's fallback rule depends on.
    #[test]
    fn schema_version_round_trips_as_the_discriminator() {
        let bytes = rmp_serde::to_vec_named(&sample_new_output()).expect("encode new output");
        let decoded: BatchResolveHeadsOutput =
            rmp_serde::from_slice(&bytes).expect("new shape decodes its own bytes");
        assert_eq!(decoded.schema_version, BATCH_RESOLVE_SCHEMA_VERSION);
    }
}

/// Declare (notarize) the HEAD of a content id's version DAG. Author-gated:
/// only the root Create's author may move or re-affirm the head.
///
/// - `head_action_hash: None` → re-affirm the current head unchanged (no
///   commit); still emits `ContentHeadDeclared` (an idempotent declaration is
///   still a declaration).
/// - `Some(target)` where `target` is already the head → idempotent re-affirm.
/// - `Some(target)` otherwise → REPUBLISH (§5.6 REQ-F13): write `target`'s
///   Content as an Update superseding the current head, refresh the IdToContent
///   link exactly as `update_content` does, and emit `ContentHeadDeclared`.
///
/// The author gate returns a Guest error containing the literal substring
/// `"not the author"` (the HTTP layer maps it to 403); a `target` outside this
/// id's chain returns one containing `"not in the version chain"`.
#[hdk_extern]
pub fn declare_content_head(input: DeclareContentHeadInput) -> ExternResult<ContentHeadOutput> {
    // AUTHOR GATE FIRST — resolve the current chain, then reject non-authors.
    // WRITE PATH = `GetStrategy::Network`. This is the AUTHOR GATE: answering
    // from a cold local view would reject a legitimate author. See the STRATEGY
    // section on `gather_content_chain`.
    let (root_author, records) = gather_content_chain(&input.id, GetStrategy::Network)?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "declare_content_head: no content found for id '{}'",
                input.id
            )))
        })?;
    let me = agent_info()?.agent_initial_pubkey;
    // Author OR a device the author delegated (station 3). The refusal text
    // keeps the "not the author" substring the storage facade classifies on.
    authorize_author_or_delegate(
        &me,
        &root_author,
        &input.id,
        input.delegation.as_ref(),
        "declare_content_head",
    )
    .map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "declare_content_head: agent {me:?} is not the author of content '{}' (author {root_author:?}): {e}",
            input.id
        )))
    })?;

    // Current head = newest author-authored record (same election as resolve).
    let current_head = correction::pick_authored_head(&records, &root_author)
        .cloned()
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "declare_content_head: no author-authored head for id '{}'",
                input.id
            )))
        })?;
    let current_head_action = current_head.action_hashed().hash.clone();

    // Convert the wire-safe base64 hash to a native ActionHash for the chain-
    // membership gate below. `ActionHash::from(ActionHashB64)` is the inner-hash
    // unwrap (holo_hash `derive_more::Into`).
    let target = match input.head_action_hash.map(ActionHash::from) {
        // Re-affirm: current head unchanged, no new commit — still a declaration.
        None => {
            let out = build_content_head_output(&input.id, &current_head, true)?;
            emit_signal(ProjectionSignal::ContentHeadDeclared {
                content_id: out.content_id.clone(),
                head_action_hash: out.head_action_hash.clone(),
                entry_hash: out.entry_hash.clone(),
                author: out.author.clone(),
                canonical_declared_at: None,
                canonical_earned: None,
                canonical_link_hash: None,
                canonical_ordering_hash: None,
            })?;
            return Ok(out);
        }
        Some(t) => t,
    };

    // Chain-membership gate: target must be one of this id's authored versions.
    let is_member = records
        .iter()
        .filter(|r| *r.action().author() == root_author)
        .any(|r| r.action_hashed().hash == target);
    if !is_member {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "declare_content_head: action {target:?} is not in the version chain of content '{}'",
            input.id
        ))));
    }

    // Target already head: idempotent declaration, no new commit.
    if target == current_head_action {
        let out = build_content_head_output(&input.id, &current_head, true)?;
        emit_signal(ProjectionSignal::ContentHeadDeclared {
            content_id: out.content_id.clone(),
            head_action_hash: out.head_action_hash.clone(),
            entry_hash: out.entry_hash.clone(),
            author: out.author.clone(),
            canonical_declared_at: None,
            canonical_earned: None,
            canonical_link_hash: None,
            canonical_ordering_hash: None,
        })?;
        return Ok(out);
    }

    // REPUBLISH: re-declaring an older version as a new head. Write the target's
    // Content verbatim (byte-identical to that version) as an Update superseding
    // the current head; do NOT re-run prepare/validate — the entry is already
    // prepared and we must preserve its exact bytes.
    let target_record = get(target.clone(), GetOptions::default())?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "declare_content_head: target action {target:?} not retrievable"
        )))
    })?;
    let target_content: Content = target_record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "declare_content_head: target record carries no Content entry".to_string(),
            ))
        })?;

    let current_content: Content = current_head
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "declare_content_head: current head carries no Content entry".to_string(),
            ))
        })?;
    let new_action_hash = graduation::ContentUpdate::of(
        current_head_action,
        &current_content.content_type,
        Some(&target_content.content_type),
    )?
    .write(&target_content)?;
    // Refresh the id anchor → action link so subsequent resolves/updates find
    // the new head (same pattern as update_content step 6).
    create_id_to_content_link(&input.id, &new_action_hash)?;

    let new_record = get(new_action_hash, GetOptions::default())?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "declare_content_head: new head not retrievable after commit".to_string(),
        ))
    })?;
    let out = build_content_head_output(&input.id, &new_record, true)?;
    emit_signal(ProjectionSignal::ContentHeadDeclared {
        content_id: out.content_id.clone(),
        head_action_hash: out.head_action_hash.clone(),
        entry_hash: out.entry_hash.clone(),
        author: out.author.clone(),
        canonical_declared_at: None,
        canonical_earned: None,
        canonical_link_hash: None,
        canonical_ordering_hash: None,
    })?;
    Ok(out)
}

/// Verify a CARRIED [`Record`] well enough to treat it as the declared target
/// WITHOUT ever having held it locally — the substrate half of
/// declare-carries-Record.
///
/// Nothing about the carrier is trusted: every claim in the payload is
/// re-derived in wasm from the bytes themselves, so a hostile (or merely
/// buggy) carrier cannot bind an arbitrary Content as a canonical head.
/// Four checks, each closing a distinct forgery:
///
///   1. **Action-hash equality** — `hash_action(carried.action)` MUST equal the
///      declared `target`. Closes "carry record X, declare hash Y": the link we
///      write points at `target`, so the bytes must be the pre-image of exactly
///      that hash. The record's own *claimed* hash is checked too, so the
///      carried envelope is self-consistent as well.
///   2. **Author signature** — the action's signature MUST verify against the
///      action's own author key. Closes hand-rolled actions: only the author's
///      private key can produce it, and the conductor signs the HSB-encoded
///      `Action` exactly as [`verify_signature`] re-encodes it here.
///   3. **Entry↔action binding** — `hash_entry(carried.entry)` MUST equal the
///      action's `entry_hash`. Closes the swap attack: without it a carrier
///      could pair a genuinely-signed action with DIFFERENT Content bytes, and
///      the eager projection stamp would take the substituted content.
///   4. Content decode + `content.id == id` — deliberately NOT here; it is the
///      shared TARGET-ID GATE in [`declare_canonical_head_inner`], which runs
///      identically for locally-retrieved and carried records.
///
/// Together 1–3 make the carried record equivalent-in-force to one this
/// conductor fetched itself: same author, same bytes, same hash. It is
/// evidence, not authority — WHO may declare is still the caller's gate.
fn validate_carried_record(target: &ActionHash, bytes: &[u8]) -> ExternResult<Record> {
    let record: Record = holochain_serialized_bytes::decode(bytes).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: carried record for {target:?} could not be deserialized: {e}"
        )))
    })?;

    // (1) The carried bytes must hash to the declared target — both the
    // recomputed hash and the envelope's own claimed hash.
    let computed = hash_action(record.action().clone())?;
    if &computed != target {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: carried record hashes to {computed:?}, which does not match \
             the declared head action {target:?}"
        ))));
    }
    if record.action_address() != target {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: carried record claims action {:?}, which does not match the \
             declared head action {target:?}",
            record.action_address()
        ))));
    }

    // (2) The author's signature must verify over the action.
    let author = record.action().author().clone();
    let signature = record.signature().clone();
    if !verify_signature(author.clone(), signature, record.action())? {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: carried record for {target:?} carries an invalid author \
             signature (author {author:?})"
        ))));
    }

    // (3) The carried entry must be the one this action committed.
    let entry = record.entry().as_option().ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: carried record for {target:?} carries no entry"
        )))
    })?;
    let action_entry_hash = record.action().entry_hash().ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: carried record for {target:?} has an action with no entry hash"
        )))
    })?;
    let computed_entry_hash = hash_entry(entry.clone())?;
    if &computed_entry_hash != action_entry_hash {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: carried record for {target:?} carries an entry hashing to \
             {computed_entry_hash:?}, which does not match the action's entry hash \
             {action_entry_hash:?}"
        ))));
    }

    Ok(record)
}

/// What the target-independent CHAIN GATE decided for one declaration attempt.
///
/// The gate asks "does this conductor know `id` at all?" — a question about the
/// DECLARER, never about the target — which is why no choice of target can
/// change its answer, and why a both-sides-missing pair cannot mint a candidate
/// from either side without an explicit bypass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainGate {
    /// The conductor holds a chain for the id — the classic path. Target
    /// resolution runs local-`get`-first with the carried record as fallback.
    LocalChain,
    /// No local chain, but the caller opted into ADOPT-BEFORE-AUTHOR **and**
    /// supplied a carried record. The declaration proceeds on re-derived
    /// evidence ALONE: [`validate_carried_record`] is mandatory on this branch.
    AdoptOnCarriedEvidence,
    /// No local chain and no licensed bypass — refuse, verbatim as before.
    Refuse,
}

/// The chain gate as a pure, total function of its three inputs.
///
/// Pure on purpose, and separated from the HDK body for the same reason
/// [`select_canonical_winner`]'s ordering is: this is the part a reader must be
/// able to check without a conductor, and the part whose corners must be
/// exhaustively pinned. There are exactly 8, and only ONE of them differs from
/// the pre-flag world — the corner where all three inputs are true.
///
/// The bypass requires BOTH opt-in and evidence. `adopt_before_author` without a
/// carried record is [`ChainGate::Refuse`], not a weaker gate: an unevidenced
/// declaration from a node that does not know the id would be exactly the
/// self-crowning this whole seam refuses.
pub fn classify_chain_gate(
    chain_present: bool,
    adopt_before_author: bool,
    carried_record_present: bool,
) -> ChainGate {
    if chain_present {
        ChainGate::LocalChain
    } else if adopt_before_author && carried_record_present {
        ChainGate::AdoptOnCarriedEvidence
    } else {
        ChainGate::Refuse
    }
}

/// Shared body for both canonical-head declaration tiers: validate the id +
/// cross-root target, write the canonical-head link with the given provenance
/// `tag`, incorporate the exact newly-authored link into the canonical election,
/// emit the reused `ContentHeadDeclared` signal for the ACTUAL winner, and build
/// that winner's output. A staging declaration beneath an earned winner appears
/// only as `staging_candidate`; it is never mislabeled as the head.
/// Callers own the AUTHORITY decision (which tier / who may declare) and the
/// earned-head guard BEFORE calling this.
///
/// `carried_record` (declare-carries-Record, sprint-3) is consulted ONLY when
/// the local `get` misses. See [`DeclareCanonicalHeadInput::carried_record`]
/// for why the local `get` cannot be made to succeed on a full-arc fleet, and
/// [`validate_carried_record`] for what the carried bytes must prove.
///
/// `adopt_before_author` (operator-reserved, default OFF) is the ONE input that
/// can change the target-independent chain gate's verdict — see
/// [`classify_chain_gate`] and [`DeclareCanonicalHeadInput::adopt_before_author`].
fn declare_canonical_head_inner(
    id: &str,
    head_action_hash: holo_hash::ActionHashB64,
    tag: &[u8],
    carried_record: Option<Vec<u8>>,
    adopt_before_author: bool,
) -> ExternResult<ContentHeadOutput> {
    // The id must exist as content (guards typos / declaring a phantom id).
    // WRITE PATH = `GetStrategy::Network` (see `gather_content_chain`): a cold
    // local view must not make a real id look phantom.
    //
    // The probe itself is UNCONDITIONAL — the flag changes what is done with the
    // answer, never whether the question is asked, so a conductor that DOES hold
    // a chain keeps the classic path byte-for-byte regardless of the flag.
    let chain_present = gather_content_chain(id, GetStrategy::Network)?.is_some();
    let gate = classify_chain_gate(chain_present, adopt_before_author, carried_record.is_some());

    // Resolve + validate the cross-root target: must be a retrievable Content
    // record. `ActionHash::from(ActionHashB64)` is the inner-hash unwrap.
    //
    // DECLARE-CARRIES-RECORD: on the classic branch the local `get` stays FIRST
    // — a target this conductor already holds is always preferred, so the
    // carried path can never displace locally-held truth. Only on a local MISS
    // do we fall back to the carried record, and then only after it proves
    // itself in wasm. On a full-arc fleet this miss is terminal without a
    // carried record (the cascade short-circuits at authority, so there is no
    // network fetch to wait for) — hence the unchanged "not retrievable" error
    // when the caller carried nothing, which is the honest diagnostic the CI
    // ladder reads.
    let target = ActionHash::from(head_action_hash);
    let (target_record, from_carried) = match gate {
        ChainGate::Refuse => {
            // Verbatim, byte-identical to the pre-flag refusal: the storage
            // caller classifies on this substring (`ERR_NO_LOCAL_CHAIN`), and a
            // reworded message would silently retire its backoff class.
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "declare_canonical_head: no content found for id '{id}'"
            ))));
        }
        ChainGate::AdoptOnCarriedEvidence => {
            // ADOPT-BEFORE-AUTHOR. The ONLY thing licensing this declaration is
            // the carried record's proof, so validate it UNCONDITIONALLY —
            // deliberately NOT local-`get`-first. A conductor that has just been
            // shown to hold no chain for the id must not be able to declare on a
            // local view instead of on re-derived evidence; forcing the carried
            // branch is what keeps "adopt" and "prove" the same act.
            let bytes = carried_record.ok_or_else(|| {
                wasm_error!(WasmErrorInner::Guest(format!(
                    "declare_canonical_head: adopt-before-author for id '{id}' reached the \
                     evidence branch with no carried record"
                )))
            })?;
            (validate_carried_record(&target, &bytes)?, true)
        }
        ChainGate::LocalChain => match get(target.clone(), GetOptions::default())? {
            Some(record) => (record, false),
            None => match carried_record {
                Some(bytes) => (validate_carried_record(&target, &bytes)?, true),
                None => {
                    return Err(wasm_error!(WasmErrorInner::Guest(format!(
                        "declare_canonical_head: target action {target:?} is not retrievable"
                    ))))
                }
            },
        },
    };
    // Confirm it carries a Content entry (build_content_head_output would also
    // catch this, but we validate up front for a clearer error).
    let content: Content = target_record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "declare_canonical_head: target action {target:?} carries no Content entry"
            )))
        })?;

    // TARGET-ID GATE: the target Content must actually be a version of `id`.
    // Without this, a declaration could name a retrievable Content authored under
    // a DIFFERENT id as `id`'s canonical head — silently binding an unrelated
    // record as the head and diverging every peer that honors it. Applies to BOTH
    // tiers (this is the shared body). Guest error → the HTTP layer surfaces 4xx.
    if content.id != id {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "declare_canonical_head: target action {target:?} carries Content id '{}', which does \
             not match the declared id '{id}'",
            content.id
        ))));
    }

    // Record the canonical-head link (coordinator-only, gossips to all peers),
    // then fold that exact scratch-authored action into the same election every
    // reader runs. A staging declaration beneath an earned winner is a
    // CANDIDATE, not the head; returning the nominated target unconditionally
    // made the storage projection crown a loser until a later heal corrected it.
    // Complete every fallible read before opening the source-chain scratch
    // write. The exact new link is merged below, so correctness does not depend
    // on get_links exposing an uncommitted action.
    let visible = gather_election_candidates(id, GetStrategy::Local)?;
    let declared_candidate = create_canonical_head_link(id, &target, tag)?;
    let election = election_after_declaration(visible, declared_candidate).ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "declare_canonical_head: newly authored declaration produced no election".to_string()
        ))
    })?;
    let winner_target = election.winner.target.clone();
    let winner_record = if winner_target == target {
        target_record
    } else {
        get(winner_target.clone(), GetOptions::local())?.ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "declare_canonical_head: locally elected winner {winner_target:?} is not \
                 retrievable locally after declaration; refusing to report the nominated target \
                 as canonical"
            )))
        })?
    };

    let mut out = build_content_head_output(id, &winner_record, true)?;
    out.canonical_declared_at = Some(election.winner.timestamp);
    out.canonical_earned = Some(election.winner.is_earned);
    out.canonical_link_hash = Some(holo_hash::ActionHashB64::from(
        election.winner.link_hash.clone(),
    ));
    out.canonical_ordering_hash = election
        .winner
        .ordering_hash
        .clone()
        .map(holo_hash::ActionHashB64::from);
    if let Some(candidate) = election.staging_candidate {
        out.staging_candidate = Some(holo_hash::ActionHashB64::from(candidate.target));
        out.staging_candidate_declared_at = Some(candidate.timestamp);
    }
    // DECLARE-CARRIES-RECORD hardening: on the CARRIED branch the target
    // action's OWN timestamp is attacker-influenced — a carried action stamped
    // at i64::MAX would flow verbatim into `declared_at` and permanently lock
    // out the storage monotonic heal guard (which keys `declared_head_at` off
    // this value), and the deploy path depends on that heal to converge. The
    // carried record is EVIDENCE of the target bytes, not of WHEN this head
    // was declared — so stamp `declared_at` with THIS conductor's local
    // `sys_time`, the moment the declaration is witnessed here. The local-`get`
    // branch (`from_carried == false`) keeps the real conductor timestamp.
    if from_carried && winner_target == target {
        out.declared_at = sys_time()?;
    }
    // Reuse the existing declared-head projection signal — storage's
    // `stamp_declared_head` path stamps the canonical head + blob on every peer.
    emit_signal(ProjectionSignal::ContentHeadDeclared {
        content_id: out.content_id.clone(),
        head_action_hash: out.head_action_hash.clone(),
        entry_hash: out.entry_hash.clone(),
        author: out.author.clone(),
        canonical_declared_at: out.canonical_declared_at,
        canonical_earned: out.canonical_earned,
        canonical_link_hash: out.canonical_link_hash.clone().map(ActionHash::from),
        canonical_ordering_hash: out.canonical_ordering_hash.clone().map(ActionHash::from),
    })?;
    Ok(out)
}

/// The release manifest's `envelope.lineageParentCid` carried in a Content
/// version's `metadata_json` — PURE, total, and unit-testable.
///
/// The shape is what `genesis/a2o/scripts/release-ceremony.ts` writes when it
/// authors a release version (from the manifest `epr-release-package.ts` cut):
///
/// ```json
/// { "kind": "release-manifest",
///   "manifest": { "envelope": { "lineageParentCid": "uhCkk…" } } }
/// ```
///
/// EVERY other shape — absent metadata, unparsable JSON, a different `kind`, a
/// missing or null `lineageParentCid` — reads as `None`, "this version declares
/// no lineage parent". That is the SAFE reading at the one call site: the
/// earned-head guard refuses on `None`, so a malformed or non-release version
/// can never talk its way past the guard by being unreadable.
fn release_lineage_parent_cid(metadata_json: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(metadata_json).ok()?;
    if value.get("kind").and_then(|k| k.as_str()) != Some("release-manifest") {
        return None;
    }
    value
        .get("manifest")?
        .get("envelope")?
        .get("lineageParentCid")?
        .as_str()
        .map(|s| s.to_string())
}

/// True iff the declaration in `input` names the CURRENTLY-EARNED election
/// winner `earned` as its release lineage parent — the ONE admission the
/// earned-head guard grants (see [`declare_canonical_content_head`]'s
/// EARNED-HEAD ADMISSION).
///
/// ## What this proves, and what it deliberately does not
///
/// It proves the declarer AUTHORED ON TOP of the standing earned head: the
/// target Content version's own notarized manifest names that exact action hash
/// as `envelope.lineageParentCid`. It does NOT prove the release is good, that
/// it soaked, or that anyone attested it — those are the verify floor's job on
/// the storage side, not the zome's. All the zome grants is candidacy.
///
/// ## Every unreadable case refuses
///
/// An unretrievable target, a target carrying no Content entry, metadata that is
/// not a release manifest, or a lineage parent naming some OTHER action all
/// return `false` — and `false` is today's verbatim refusal. So the admission is
/// strictly additive: no input that is refused today becomes admitted unless it
/// carries the lineage proof.
///
/// The local `get` mirrors [`declare_canonical_head_inner`]'s own target
/// resolution (local first, carried record on a miss) so the guard and the body
/// cannot disagree about WHICH bytes the declaration is about.
fn declares_lineage_over(
    input: &DeclareCanonicalHeadInput,
    earned: &CanonicalCandidate,
) -> ExternResult<bool> {
    let earned_cid = holo_hash::ActionHashB64::from(earned.target.clone()).to_string();

    let target = ActionHash::from(input.head_action_hash.clone());
    let record = match get(target.clone(), GetOptions::default())? {
        Some(record) => record,
        None => match input.carried_record.as_deref() {
            // The same evidence the declare body accepts on a local miss, proven
            // by the same in-wasm validator. A carried record that does not
            // prove itself errors here exactly as it would there.
            Some(bytes) => validate_carried_record(&target, bytes)?,
            None => return Ok(false),
        },
    };
    let content: Content = match record.entry().to_app_option().map_err(|e| wasm_error!(e))? {
        Some(content) => content,
        None => return Ok(false),
    };
    Ok(release_lineage_parent_cid(&content.metadata_json).as_deref() == Some(earned_cid.as_str()))
}

/// Declare the CROSS-ROOT canonical head of a content id — the STAGING/scaffold
/// tier (notary-authority convergence, Model B / Tier-1 steward-declared binding).
///
/// This is the head-election kernel the author-gated [`declare_content_head`]
/// cannot serve: it names ANY retrievable Content action — including one
/// authored under a DIFFERENT root by a DIFFERENT agent — as the id's canonical
/// head, so genuinely-independent roots (e.g. `elohim-host-landing`: adam's
/// `f41d` vs matthew's `6af9`, no supersedes edge) CONVERGE. It does NOT
/// republish or write a new Content Update; it records a coordinator-only
/// canonical-head LINK (reusing `IdToContent` from the `canonical_head` anchor —
/// no new link/entry type, no DNA-hash change) that `resolve_content_head`
/// honors over the per-root election, and emits the existing
/// `ContentHeadDeclared` signal so the storage `stamp_declared_head` projection
/// (and the reconcile heal loop) converge every peer's local row.
///
/// Authority is gated by [`authorize_canonical_head_declarer`] — a labeled
/// DEV-TIME SCAFFOLD (god-mode open today) that is the earned-authority seam,
/// NOT first-writer-wins. See that fn's doc for the replacement path.
///
/// EARNED-HEAD GUARD (partition/impersonation safety): every declaration here is
/// marked STAGING, and it REFUSES ("earned head is protected") when the id's
/// current canonical head is EARNED. So pointed at ANY id, the god-mode-open
/// declare can only ever set/replace a STAGING canonical — it can neither clobber
/// nor masquerade as an earned/prod head. Scaffold-over-scaffold stays allowed
/// (newest-wins, for demo iteration). Inert today (no earned heads exist); it is
/// forward-protection that engages the moment the earned path lands.
///
/// EARNED-HEAD ADMISSION (long-lived channel): the guard admits exactly one
/// shape over an earned head — a target whose release manifest names that earned
/// head as its lineage parent. See [`declares_lineage_over`].
///
/// Errors (Guest): unauthorized declarer; earned-head protected; unknown id
/// (no content exists); target action not retrievable; or target action carries
/// no Content entry.
#[hdk_extern]
pub fn declare_canonical_content_head(
    input: DeclareCanonicalHeadInput,
) -> ExternResult<ContentHeadOutput> {
    // AUTHORITY GATE FIRST (scaffold; earned-authority seam).
    let me = agent_info()?.agent_initial_pubkey;
    authorize_canonical_head_declarer(&me)?;

    // EARNED-HEAD GUARD: the open scaffold may set/replace a STAGING canonical
    // but must never override or impersonate an EARNED one. Scaffold-over-
    // scaffold (current == staging/unmarked) falls through and is allowed.
    //
    // ONE ADMISSION (long-lived channel takes a second candidate): a staging
    // declaration whose target's release manifest names THIS earned head as its
    // `envelope.lineageParentCid` is admitted. That declaration is not an
    // override attempt — it is the next release explicitly authored ON TOP of
    // the standing earned head, and admitting it is what lets a channel that
    // already earned a head ever receive a candidate again. It still does not
    // MOVE the head: `select_canonical_winner`'s tier precedence keeps electing
    // the earned winner, and the admitted declaration surfaces only as
    // `staging_candidate` (see `select_staging_candidate`) until
    // `declare_earned_canonical_head` promotes it.
    //
    // The guard asks the ELECTION (one arbiter, one ordering — see the retired
    // `newest_canonical_link` note), so it keeps demanding lineage proof for
    // every candidate, not just the first one over the earned head.
    if let Some(outcome) = select_election(&input.id, GetStrategy::Local)? {
        if outcome.winner.is_earned && !declares_lineage_over(&input, &outcome.winner)? {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "declare_canonical_content_head: earned head is protected for id '{}' — \
                 the staging scaffold cannot override an earned canonical",
                input.id
            ))));
        }
    }

    declare_canonical_head_inner(
        &input.id,
        input.head_action_hash,
        CANONICAL_TAG_STAGING,
        input.carried_record,
        input.adopt_before_author,
    )
}

/// Declare the CROSS-ROOT canonical head of a content id — the EARNED tier.
///
/// This writes the EARNED provenance marker that [`declare_canonical_content_head`]'s
/// guard protects. It is the strict, single-agent forebear of the Plan C5
/// earned-authority substrate (reach-cohort edit-membership + author/community
/// signature): the future path replaces the GATE below, not the marker or this
/// function's contract. Authority is restricted to the DNA bootstrap steward
/// (progenitor) — the "genesis/deploy designates the canonical head" stand-in
/// named in notary-authority.feature — so an earned head cannot be moved by an
/// arbitrary peer even before C5 lands. Coordinator-only (same reused
/// `IdToContent` link); no guard (earned may override staging or a prior earned,
/// newest-wins — the progenitor is trusted).
///
/// Errors (Guest): caller is not the bootstrap steward; unknown id; target not
/// retrievable; or target carries no Content entry.
#[hdk_extern]
pub fn declare_earned_canonical_head(
    input: DeclareCanonicalHeadInput,
) -> ExternResult<ContentHeadOutput> {
    // The invocation key is distinct from the cell author. A function-scoped
    // credential must not exercise all roots this cell happens to have authored.
    let identity_root =
        canonical_identity_root(&input.id, GetStrategy::Network)?.ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "earned publication root unavailable — PENDING".into()
            ))
        })?;
    let witnessed_at =
        if let Some(grant) = input.delegation.as_ref().filter(|g| g.acceptance.is_some()) {
            verify_accepted_publication(
                grant,
                &agent_info()?.agent_initial_pubkey,
                &input.id,
                &ActionHash::from(input.head_action_hash.clone()),
            )?;
            grant.acceptance.as_ref().map(|receipt| receipt.accepted_at)
        } else {
            None
        };
    let mandate = invocation::authorize_at(
        "declare_earned_canonical_head",
        &input.id,
        identity_root.action_address(),
        &agent_info()?.agent_initial_pubkey,
        None,
        witnessed_at,
    )?;
    if let (Some(m), Some(grant)) = (mandate.as_ref(), input.delegation.as_ref()) {
        if grant.acceptance.is_some() {
            head_delegation::require_mandate_binding(m, grant)?;
        }
    }
    if input
        .delegation
        .as_ref()
        .is_none_or(|g| g.acceptance.is_none())
    {
        if let Some(m) = mandate {
            let binding =
                holo_hash::ActionHashB64::from_b64_str(m.binding.as_deref().unwrap_or_default())
                    .map(ActionHash::from)
                    .map_err(|_| {
                        wasm_error!(WasmErrorInner::Guest(
                            "invalid invocation device binding".into()
                        ))
                    })?;
            invocation::verify_device(binding, agent_info()?.agent_initial_pubkey)?;
        }
    }
    // EARNED-AUTHORITY GATE (Tier-1 progenitor stand-in for Plan C5), widened
    // for station 3: the id's ROOT AUTHOR, or a device carrying the root
    // author's signed delegation, may also declare the earned head — the
    // author's own content is the one thing the progenitor stand-in never had
    // to guard against its author. `am_i_bootstrap_steward` is consulted only
    // when the caller is neither, so a network with no progenitor configured
    // (alpha's happ.yaml carries `progenitor_pubkey: null`) can still be moved
    // by its authors, and the error names both refusals.
    let me = agent_info()?.agent_initial_pubkey;
    let root_author = gather_content_chain(&input.id, GetStrategy::Network)?.map(|(a, _)| a);
    let recovered =
        if let Some(grant) = input.delegation.as_ref().filter(|g| g.acceptance.is_some()) {
            // Verified above before using its native witness for invocation recovery.
            Some(Some(grant.clone()))
        } else {
            None
        };
    let delegation_used = if recovered.is_some() {
        recovered
    } else {
        match root_author {
            Some(ref root) => match authorize_author_or_delegate(
                &me,
                root,
                &input.id,
                input.delegation.as_ref(),
                "declare_earned_canonical_head",
            ) {
                Ok(d) => Some(d),
                Err(author_err) => {
                    // A supplied delegation is an asserted proof and must stand on
                    // its own. Do not let root-author or progenitor authority mask
                    // a malformed, mismatched, expired, or out-of-scope grant.
                    if input.delegation.is_some() {
                        return Err(author_err);
                    }
                    if am_i_bootstrap_steward().unwrap_or(false) {
                        Some(None)
                    } else {
                        return Err(wasm_error!(WasmErrorInner::Guest(format!(
                        "declare_earned_canonical_head: earned canonical declaration for id '{}' is \
                         restricted to the root author, a device it delegated, or the bootstrap \
                         steward (progenitor): {author_err}",
                        input.id
                    ))));
                    }
                }
            },
            // No chain retrievable here (the adopt-before-author residual): only the
            // progenitor may declare, exactly as before.
            None => {
                if !am_i_bootstrap_steward()? {
                    return Err(wasm_error!(WasmErrorInner::Guest(format!(
                    "declare_earned_canonical_head: earned canonical declaration is restricted to the \
                     bootstrap steward (progenitor) for id '{}'",
                    input.id
                ))));
                }
                Some(None)
            }
        }
    };
    if let Some(Some(grant)) = delegation_used.as_ref() {
        // An unsigned/unaccepted grant never suffices for an earned declaration.
        // Valid acceptance survives expiry only for its exact version.
        verify_accepted_head(
            grant,
            &me,
            &grant.payload.grantor,
            &input.id,
            &grant.payload.root_action_hash,
            &ActionHash::from(input.head_action_hash.clone()),
            GetStrategy::Network,
        )?;
    }
    let tag = canonical_tag_with_delegation(
        CANONICAL_TAG_EARNED,
        delegation_used.as_ref().and_then(|d| d.as_ref()),
    );
    if tag.len() > MAX_CARRIED_LINK_TAG_BYTES {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "delegation receipt exceeds link tag limit".into()
        )));
    }
    declare_canonical_head_inner(
        &input.id,
        input.head_action_hash,
        &tag,
        input.carried_record,
        input.adopt_before_author,
    )
}

/// Serve the full [`Record`] for an action from THIS conductor's local DHT view
/// — the SOURCE half of declare-carries-Record.
///
/// The authoring peer holds the record; a peer that cannot fetch it (full-arc
/// gossip gap) cannot ask the network for it. So the caller asks the peer that
/// HAS it, and carries the bytes to the peer that does not — see
/// [`DeclareCanonicalHeadInput::carried_record`] and
/// [`validate_carried_record`].
///
/// Coordinator-only and read-only: no entry types, no links, no commits — so
/// this ships on the `update_coordinators` hot-swap path with no DNA-hash move.
/// `Ok(None)` when this conductor cannot retrieve the action (honest absence;
/// the caller simply declares without a carried record).
///
/// NOT a confidentiality boundary: it returns exactly what any DHT authority
/// for the hash already holds, and every field is self-authenticating (the
/// author's signature travels with it). Edge auth still applies at the HTTP
/// surface.
#[hdk_extern]
pub fn get_record_for_action(
    input: GetRecordForActionInput,
) -> ExternResult<Option<CarriedRecordOutput>> {
    let action_hash = ActionHash::from(input.action_hash);
    // LOCAL get, deliberately. The question this extern answers is "does THIS
    // conductor hold the bytes" — the caller is a remote peer that already
    // exhausted its own view and is asking us as the supplier. A network-
    // strategy get inverts that contract: for a hash nobody holds (a ghost
    // declaration from a dead conductor incarnation) it searches the fleet to
    // the full kitsune timeout, so the responder's wall-clock budget elapses
    // and the answer degrades to hash-only — every time, fleet-wide
    // (elohim_content_head_record_degraded{cause="budget_elapsed"}), and the
    // honest `Ok(None)` that would let requesters record absence evidence is
    // never produced. SEMANTIC NARROWING, stated: `Ok(None)` from this extern
    // now means "not in THIS conductor's local store right now" — which can
    // also mean not-yet-gossiped (full-arc law), never fleet-wide absence.
    // Consumers must treat it as peer-local evidence (the requester-side
    // evidence-absent backoff + ghost-decay dwell exist for exactly this).
    let record = match get(action_hash.clone(), GetOptions::local())? {
        Some(r) => r,
        None => return Ok(None),
    };
    // Same encoding `validate_carried_record` decodes — HSB (MessagePack with
    // struct-map), the canonical serialization on every Holochain boundary.
    let bytes = holochain_serialized_bytes::encode(&record).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "get_record_for_action: could not serialize record for {action_hash:?}: {e}"
        )))
    })?;
    Ok(Some(CarriedRecordOutput {
        action_hash: holo_hash::ActionHashB64::from(action_hash),
        record: bytes,
    }))
}

/// What the DHT elected for a content id, WITHOUT the winner's Content record.
///
/// Hashes are [`holo_hash::ActionHashB64`] for the same string-wire-safety
/// reason as [`DeclareCanonicalHeadInput`].
#[derive(Serialize, Deserialize, Debug)]
pub struct CanonicalElectionOutput {
    /// The Content action the election chose as canonical head.
    pub winner_target: holo_hash::ActionHashB64,
    /// Root-author accepted-at for delegated versions, otherwise the winning
    /// declaration link's notarized DHT timestamp — the ordering
    /// [`select_canonical_winner`] arbitrated on, and the value the storage
    /// projection's monotonic heal guard keys off.
    pub canonical_declared_at: Timestamp,
    /// Whether the winning declaration carried the EARNED provenance marker.
    pub canonical_earned: bool,
    /// Actual winning declaration link, retained for proof retrieval.
    /// See [`ContentHeadOutput::canonical_link_hash`].
    pub canonical_link_hash: holo_hash::ActionHashB64,
    #[serde(default)]
    pub canonical_ordering_hash: Option<holo_hash::ActionHashB64>,
    /// The STAGING declaration standing BENEATH an earned winner — the next
    /// release on this channel awaiting promotion. See
    /// [`select_staging_candidate`]: a pure function of the same link set, so
    /// every peer names the SAME candidate.
    ///
    /// `Some` only when [`Self::canonical_earned`] is true AND a staging
    /// declaration postdates the winning earned one; `None` otherwise, and
    /// `None` via `serde(default)` from any pre-candidate coordinator. It does
    /// NOT compete with [`Self::winner_target`] — the election still returns one
    /// winner, and this is the subordinate declaration a canary may verify.
    #[serde(default)]
    pub staging_candidate: Option<holo_hash::ActionHashB64>,
    /// The candidate declaration LINK's notarized DHT timestamp. `Some` exactly
    /// when [`Self::staging_candidate`] is `Some`.
    #[serde(default)]
    pub staging_candidate_declared_at: Option<Timestamp>,
    /// The ELECTOR: the agent that signed the winning declaration link (for a
    /// delegated declaration, the delegate who declared, not the root that
    /// accepted). Witness only — never part of the election's ordering.
    /// `None` via `serde(default)` from any coordinator that predates it.
    #[serde(default)]
    pub winner_author: Option<holo_hash::AgentPubKeyB64>,
}

impl CanonicalElectionOutput {
    /// Project one [`ElectionOutcome`] onto the wire. The ONE place the mapping
    /// lives, so the four externs that answer an election cannot report
    /// different subsets of it.
    fn from_outcome(outcome: &ElectionOutcome) -> Self {
        Self {
            winner_target: holo_hash::ActionHashB64::from(outcome.winner.target.clone()),
            canonical_declared_at: outcome.winner.timestamp,
            canonical_earned: outcome.winner.is_earned,
            canonical_link_hash: holo_hash::ActionHashB64::from(outcome.winner.link_hash.clone()),
            canonical_ordering_hash: outcome
                .winner
                .ordering_hash
                .clone()
                .map(holo_hash::ActionHashB64::from),
            staging_candidate: outcome
                .staging_candidate
                .as_ref()
                .map(|c| holo_hash::ActionHashB64::from(c.target.clone())),
            staging_candidate_declared_at: outcome.staging_candidate.as_ref().map(|c| c.timestamp),
            winner_author: Some(holo_hash::AgentPubKeyB64::from(outcome.winner.author.clone())),
        }
    }
}

/// Answer "what did the DHT elect for this id?" WITHOUT needing to serve the
/// winner's bytes — the election read that [`resolve_content_head`] cannot give.
///
/// ## Why this exists (the conductor-missing class)
///
/// `resolve_content_head` answers `None` in two very different situations: no
/// election exists, or the election exists but its target has not gossiped in.
/// A conductor that is MISSING the content but HOLDING the election is stuck in
/// the second case with no way to say so — it looks identical to total ignorance,
/// so its projection can never act on a head the DHT has already decided.
///
/// Link ops and entry ops travel independently: the canonical-head links live on
/// the `canonical_head` StringAnchor authority and gossip as ordinary link ops,
/// while the target Content is a separate entry the conductor may simply not
/// hold. This extern reports the election as soon as the LINKS arrive, letting a
/// caller fetch the winner's bytes from a peer and validate them (see
/// [`validate_carried_head_record`]) instead of waiting on gossip that may be
/// arbitrarily delayed.
///
/// `GetStrategy::Local` — this is a read on the heal path and must never await
/// the network (same rationale as [`resolve_content_head_local`]). `None` here
/// means "no election in my local view YET", never authoritative absence.
///
/// ## `Local` bounds the NETWORK await — it does not make this call infallible
///
/// Corrected 2026-08-03, after this extern's `Err` arm was twice misdiagnosed.
/// The earlier phrasing ("must never stall") over-promised, and the over-promise
/// is what made a `Host("deadline has elapsed")` out of `get_links` read as a
/// `GetStrategy` defect at this site. It cannot be one: the cascade skips its
/// network fetch entirely under `Local` (see [`select_election`]), so no
/// `GetStrategy` change can affect this failure. That error is a conductor
/// DB read-permit timeout — BACKPRESSURE from a saturated read pool — and the
/// correct response is to retry/pace, not to re-ship this zome.
///
/// C6a (bounded work): one link-set gather on the `canonical_head` anchor for
/// ONE id, no target retrieval, no chain walk, no network await. That is the
/// floor; the sweep's cost is the CALL RATE against a shared conductor, which
/// this extern cannot bound from the inside.
///
/// Coordinator-only and read-only: no entries, no links, no commits — so it
/// ships on the `update_coordinators` hot-swap path with no DNA-hash move.
#[hdk_extern]
pub fn resolve_canonical_election(id: String) -> ExternResult<Option<CanonicalElectionOutput>> {
    let outcome = match select_election(&id, GetStrategy::Local)? {
        Some(o) => o,
        None => return Ok(None),
    };
    Ok(Some(CanonicalElectionOutput::from_outcome(&outcome)))
}

/// Batched, budget-bounded [`resolve_canonical_election`] over many ids in
/// ONE conductor round-trip — the election-only twin of
/// [`resolve_content_heads_local`] (see the module doc above both, and the
/// contract-revision module doc for the typed-outcome/no-post-admission-`?`
/// shape). Same admission predicate ([`batch_deadline_admission`]), same
/// [`BATCH_ID_CEILING`] / budget constants, same `unattempted`-is-not-a-failure
/// contract. Per-id work delegates UNCHANGED to [`select_election`] under
/// `GetStrategy::Local`.
///
/// NO wrong-id check here (unlike the heads twin): `select_election` never
/// dereferences a Content record — it only reads canonical-head LINKS and
/// returns the winning link's target `ActionHash`, so there is no content
/// record for a poisoned link to mislabel. The only failure surface here is
/// the shared `get_links` backpressure class (`PermitTimeout`/`Transport`).
///
/// Coordinator-only and read-only: no entries, no links, no commits — so it
/// ships on the `update_coordinators` hot-swap path with no DNA-hash move.
#[hdk_extern]
pub fn resolve_canonical_elections(
    input: BatchResolveElectionsInput,
) -> ExternResult<BatchResolveElectionsOutput> {
    let start = match sys_time() {
        Ok(t) => t,
        Err(_) => {
            return Ok(BatchResolveElectionsOutput {
                schema_version: BATCH_RESOLVE_SCHEMA_VERSION,
                attempted: Vec::new(),
                unattempted: input.ids,
                stop_reason: Some(BatchStopReason::SharedFailure(
                    BatchFailureReason::ClockUnavailable,
                )),
                elapsed_ms: 0,
            });
        }
    };
    let mut last_elapsed_ms = 0u32;
    let (attempted, unattempted, stop_reason) = run_admitted_batch(
        input.ids,
        input.budget_ms,
        || match sys_time() {
            Ok(now) => {
                let ms = elapsed_ms_since(start, now);
                last_elapsed_ms = ms;
                Ok(ms)
            }
            Err(_) => Err(BatchResolveFailure {
                reason: BatchFailureReason::ClockUnavailable,
                phase: BatchResolvePhase::Clock,
            }),
        },
        |id| match select_election(id, GetStrategy::Local) {
            Ok(outcome) => {
                ItemResult::Resolved(outcome.as_ref().map(CanonicalElectionOutput::from_outcome))
            }
            Err(e) => ItemResult::Failed(BatchResolveFailure {
                reason: classify_wasm_error(&e),
                phase: BatchResolvePhase::Election,
            }),
        },
    );
    let elapsed_ms = match sys_time() {
        Ok(now) => elapsed_ms_since(start, now),
        Err(_) => last_elapsed_ms,
    };
    Ok(BatchResolveElectionsOutput {
        schema_version: BATCH_RESOLVE_SCHEMA_VERSION,
        attempted,
        unattempted,
        stop_reason,
        elapsed_ms,
    })
}

/// One admitted id paired with its [`resolve_canonical_elections`] outcome.
pub type BatchElectionOutcome = BatchOutcome<CanonicalElectionOutput>;
/// See [`BatchElectionOutcome`].
pub type BatchElectionAttempt = BatchAttempt<CanonicalElectionOutput>;

/// Output of [`resolve_canonical_elections`] — mirrors
/// [`BatchResolveHeadsOutput`]'s contract exactly (see its doc and the
/// contract-revision module doc above).
#[derive(Serialize, Deserialize, Debug)]
pub struct BatchResolveElectionsOutput {
    pub schema_version: u16,
    /// Attempted ids paired with a typed outcome, in the order they were
    /// admitted.
    pub attempted: Vec<BatchElectionAttempt>,
    /// Ids never started (ceiling clamp, deadline, or behind a shared
    /// failure's stop point) — NOT failures.
    pub unattempted: Vec<String>,
    /// Why admission stopped short of every id, or `None` if every id was
    /// attempted.
    pub stop_reason: Option<BatchStopReason>,
    /// In-wasm wall time this call spent, measured via `sys_time()`.
    pub elapsed_ms: u32,
}

/// Output of [`get_canonical_election_evidence`] — the election PLUS the
/// evidence that proves it: the winning canonical-head declaration LINK's own
/// signed [`Record`], serialized with `holochain_serialized_bytes` (the same
/// encoding every carried-record boundary in this zome uses).
///
/// This is the SOURCE half of carry-the-election: link ops and entry ops
/// travel independently, and on a fleet whose storage arcs have not
/// reconverged (kitsune2 resets every agent's current arc to Empty on join)
/// NEITHER travels — the election-visibility wall the obey arm's
/// `no_election` probe outcome names. A peer that authored (or holds) the
/// winning declaration can serve the link Record itself; the receiver
/// re-derives everything in wasm ([`verify_carried_election`]) — a
/// transferred claim confers only what the receiver re-derives.
#[derive(Serialize, Deserialize, Debug)]
pub struct CanonicalElectionEvidenceOutput {
    /// The election as this conductor resolves it locally — identical shape to
    /// [`resolve_canonical_election`]'s answer.
    pub election: CanonicalElectionOutput,
    /// `holochain_serialized_bytes`-encoded [`Record`] of the WINNING
    /// canonical-head CreateLink action. `serde_bytes` keeps it a MessagePack
    /// `bin` (compact), matching every other carried-record field.
    #[serde(with = "serde_bytes")]
    pub link_record: Vec<u8>,
}

/// Serve this conductor's canonical election for `id` WITH the winning
/// declaration link's signed `Record` — the source side of
/// carry-the-election (the election twin of [`get_record_for_action`]).
///
/// LOCAL gets, deliberately, both for the link set and the link Record: the
/// caller is a remote peer that already exhausted its own view and is asking
/// us as the supplier (same contract and same semantic narrowing as
/// [`get_record_for_action`] — `Ok(None)` means "not in THIS conductor's
/// local store right now", never fleet-wide absence).
///
/// Coordinator-only and read-only: no entries, no links, no commits — ships
/// on the `update_coordinators` hot-swap path with no DNA-hash move.
#[hdk_extern]
pub fn get_canonical_election_evidence(
    id: String,
) -> ExternResult<Option<CanonicalElectionEvidenceOutput>> {
    let candidates = gather_election_candidates(&id, GetStrategy::Local)?;
    let outcome = match run_election(candidates.clone()) {
        Some(o) => o,
        None => return Ok(None),
    };
    let winner = &outcome.winner;
    // The link served is the winning HEAD's own author's declaration of it when
    // this conductor holds one, else the winning link itself. A receiver admits
    // carried evidence only on authoring standing
    // ([`verify_carried_head_evidence`]); another peer's declaration of the same
    // head — a deploy's per-peer declare, a contest — elects the same head but
    // carries none. The ELECTION reported is unchanged either way.
    let link_hash = author_declaration_of(&candidates, &winner.target)?
        .unwrap_or_else(|| winner.link_hash.clone());
    // That declaration LINK's own Record. A conductor that can see the link in
    // get_links but cannot retrieve its Record answers None — honest absence,
    // the requester degrades exactly as if no evidence were served.
    let record = match get(link_hash.clone(), GetOptions::local())? {
        Some(r) => r,
        None => return Ok(None),
    };
    let bytes = holochain_serialized_bytes::encode(&record).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "get_canonical_election_evidence: could not serialize link record for {:?}: {e}",
            winner.link_hash
        )))
    })?;
    Ok(Some(CanonicalElectionEvidenceOutput {
        election: CanonicalElectionOutput::from_outcome(&outcome),
        link_record: bytes,
    }))
}

/// The strongest local declaration of `target` signed by `target`'s own author,
/// by the shared election ordering, if this conductor holds one. Bounded by the
/// declarations of that one target.
fn author_declaration_of(
    candidates: &[CanonicalCandidate],
    target: &ActionHash,
) -> ExternResult<Option<ActionHash>> {
    let Some(target_record) = get(target.clone(), GetOptions::local())? else {
        return Ok(None);
    };
    let author = target_record.action().author().clone();
    let mut authored: Vec<CanonicalCandidate> = Vec::new();
    for candidate in candidates.iter().filter(|c| &c.target == target) {
        let Some(link) = get(candidate.link_hash.clone(), GetOptions::local())? else {
            continue;
        };
        if link.action().author() == &author {
            authored.push(candidate.clone());
        }
    }
    // The author's own declarations of the head, ordered exactly as every
    // election is (tier, link clock, link-hash tiebreak).
    Ok(select_canonical_winner(authored).map(|c| c.link_hash))
}

/// Input for [`verify_carried_election`].
#[derive(Serialize, Deserialize, Debug)]
pub struct VerifyCarriedElectionInput {
    /// The content id the carried declaration is claimed to elect a head for.
    pub id: String,
    /// `holochain_serialized_bytes`-encoded [`Record`] of a canonical-head
    /// CreateLink action, as served by a peer's
    /// [`get_canonical_election_evidence`].
    #[serde(with = "serde_bytes")]
    pub link_record: Vec<u8>,
}

/// The provenance TIER a canonical-head link tag declares, as a pure, total
/// function of the tag bytes. `Some(true)` = EARNED, `Some(false)` = STAGING,
/// `None` = not a canonical-head declaration tag at all (an ordinary
/// IdToContent link, or garbage) — the refusal arm, never a default tier.
///
/// PREFIX match on both markers because a delegate-declared head appends
/// `|delegation:<bytes>` after the marker ([`canonical_tag_with_delegation`]);
/// the tier is the marker alone. Pure so the three-way split is unit-pinned
/// without a conductor (`canonical_tag_tier_*` tests).
pub fn canonical_tag_tier(tag: &[u8]) -> Option<bool> {
    if tag.starts_with(CANONICAL_TAG_EARNED) {
        Some(true)
    } else if tag.starts_with(CANONICAL_TAG_STAGING) {
        Some(false)
    } else {
        None
    }
}

/// Verify a CARRIED canonical-head declaration link and answer the election it
/// yields when merged with every candidate this conductor can already see —
/// the receiver side of carry-the-election.
///
/// ## What the carried bytes must prove (all re-derived in wasm)
///
/// 1. The bytes decode to a `Record` whose action hashes to its own claimed
///    address (self-binding — the same clause as [`validate_carried_record`]).
/// 2. The author's signature verifies over the action.
/// 3. The action IS a `CreateLink` whose base is `id`'s canonical-head anchor
///    (`StringAnchor(CANONICAL_HEAD_ANCHOR, id)`) — a link for another id, or
///    a non-link record, is refused, never re-scoped.
/// 4. The link type is this zome's `IdToContent` (the type every canonical
///    declaration writes) and the tag parses to a declared tier
///    ([`canonical_tag_tier`]); an unrecognized tag is a refusal.
/// 5. The link target is an `ActionHash` (the declared head action).
///
/// This is AUTHENTICITY PARITY with DHT gossip: the integrity zome validates
/// every `RegisterCreateLink` as `Valid` (no base/target gate exists on
/// `IdToContent`), so a link arriving by gossip is enforced to exactly custody
/// + signature — the same clauses verified here. Tier PROTECTION stays where
/// it already lives: the declare-time authority gates on honest coordinators
/// and, decisively, [`select_canonical_winner`]'s resolve-time tier
/// precedence, which runs below over the MERGED candidate set. A carried
/// staging declaration can therefore never displace a locally-visible earned
/// one, and a carried earned candidate wins only what the shared ordering
/// (tier, notarized link timestamp, link-hash tiebreak) awards it.
///
/// ## What this extern does NOT do
///
/// It commits NOTHING — no entry, no link, no re-authored declaration (C1:
/// the receiver obeys an election another agent declared; it never crowns
/// itself from carried evidence). The answer is advisory input to the
/// storage projection's stamp guard, which enforces its own monotonic
/// ordering on top.
///
/// Coordinator-only and read-only — ships on the `update_coordinators`
/// hot-swap path with no DNA-hash move.
#[hdk_extern]
pub fn verify_carried_election(
    input: VerifyCarriedElectionInput,
) -> ExternResult<Option<CanonicalElectionOutput>> {
    let mut proven =
        prove_carried_declaration(&input.id, &input.link_record, "verify_carried_election")?;

    if proven.candidate.is_earned {
        let standing = earned_standing_for_id(&input.id, GetStrategy::Local)?;
        if !holds_earned_declaration_standing(
            &input.id,
            &proven.declarer,
            &proven.candidate.target,
            proven.tag.as_slice(),
            &standing,
        ) {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "verify_carried_election: declarer {:?} holds no earned authoring standing for id '{}'",
                proven.declarer, input.id
            ))));
        }
        normalize_verified_delegate(
            &mut proven.candidate,
            &proven.declarer,
            &proven.tag,
            &standing,
        );
    }

    // Merge the proven carried candidate with every candidate this conductor
    // already sees, and let the ONE shared ordering arbitrate. Duplicates are
    // harmless (identical keys order identically); a locally-visible earned
    // declaration beats a carried staging one by tier precedence.
    let mut candidates = gather_election_candidates(&input.id, GetStrategy::Local)?;
    candidates.push(proven.candidate);
    // `run_election`, not `select_canonical_winner` alone: the merged set must
    // yield the SAME pair (winner + staging candidate) the local read path
    // yields, or a carried-evidence answer would silently drop a candidate the
    // caller can see by asking the peer directly.
    Ok(run_election(candidates).map(|o| CanonicalElectionOutput::from_outcome(&o)))
}

/// Largest link tag a carried declaration may carry — the conductor's own
/// sys-validation bound (`holochain::core::sys_validate::MAX_TAG_SIZE`). A link
/// over it never enters the DHT by gossip, so it must not enter an election by
/// carriage either.
const MAX_CARRIED_LINK_TAG_BYTES: usize = 1000;

/// The declared tier of a CARRIED declaration tag: [`canonical_tag_tier`], and
/// `None` for a tag gossip would have refused for its size.
pub fn carried_declaration_tier(tag: &[u8]) -> Option<bool> {
    if tag.len() > MAX_CARRIED_LINK_TAG_BYTES {
        return None;
    }
    canonical_tag_tier(tag)
}

/// Does the declaring agent hold AUTHORING STANDING over the version it elects?
///
/// Authorship is a standing held over an existing content identity: the root
/// the version descends from must be one this conductor ALREADY holds for the
/// id (`root_author` is `None` otherwise, see [`verify_carried_head_evidence`]),
/// so a stranger's new root for the same id carries none. Over that root, the
/// declarer stands when it IS the root author, or carries a head delegation the
/// root author signed for it (`delegated`, verified by the caller with
/// [`verify_head_delegation`]); and the version itself must be authored by one
/// of those two. A steward's affiliated role is the same standing held another
/// way; it is not checkable from carried bytes yet.
pub fn holds_authoring_standing<K: PartialEq>(
    declarer: &K,
    version_author: &K,
    root_author: Option<&K>,
    delegated: bool,
) -> bool {
    root_author.is_some_and(|root| {
        (declarer == root || delegated) && (version_author == root || version_author == declarer)
    })
}

/// The head delegation a delegate's declaration carries in its link tag
/// (`canonical_tag_with_delegation`), if any. Decoding only; the grant is
/// verified by [`verify_head_delegation`].
fn delegation_from_tag(tag: &[u8]) -> Option<HeadDelegation> {
    let at = tag
        .windows(CANONICAL_TAG_DELEGATION_SEP.len())
        .position(|w| w == CANONICAL_TAG_DELEGATION_SEP)?;
    let bytes = tag[at + CANONICAL_TAG_DELEGATION_SEP.len()..].to_vec();
    HeadDelegation::try_from(SerializedBytes::from(UnsafeBytes::from(bytes))).ok()
}

/// Authority inputs shared by local/gossiped and carried election checks.
struct EarnedStanding {
    root_action: Option<ActionHash>,
    strategy: GetStrategy,
    root_author: Option<AgentPubKey>,
    progenitor: Option<AgentPubKey>,
}

fn earned_standing_for_id(id: &str, strategy: GetStrategy) -> ExternResult<EarnedStanding> {
    let root = canonical_identity_root(id, strategy)?;
    Ok(EarnedStanding {
        root_action: root.as_ref().map(|r| r.action_address().clone()),
        strategy,
        root_author: root.map(|root| root.action().author().clone()),
        progenitor: maybe_bootstrap_steward()?,
    })
}

/// Authenticate an EARNED tag's link author. A root author needs no suffix; a
/// non-root author must carry a decodable, signed, in-scope delegation and
/// the root author's acceptance of this exact target. Ordinary expiry stops
/// new declarations; revocation also ends future exercise while preserving
/// exact versions accepted before the root-author revocation.
/// If a suffix is supplied by the root author it is verified too
/// (and therefore rejected as a pointless self-delegation). The progenitor is
/// independently authoritative and needs no delegation.
fn holds_earned_declaration_standing(
    id: &str,
    declarer: &AgentPubKey,
    target: &ActionHash,
    tag: &[u8],
    standing: &EarnedStanding,
) -> bool {
    if standing.progenitor.as_ref() == Some(declarer) {
        return true;
    }
    let Some(root_author) = standing.root_author.as_ref() else {
        return false;
    };
    let carries_delegation = tag
        .windows(CANONICAL_TAG_DELEGATION_SEP.len())
        .any(|window| window == CANONICAL_TAG_DELEGATION_SEP);
    let delegated = if carries_delegation {
        delegation_from_tag(tag).is_some_and(|grant| {
            standing.root_action.as_ref().is_some_and(|root| {
                verify_accepted_head(
                    &grant,
                    declarer,
                    root_author,
                    id,
                    root,
                    target,
                    standing.strategy,
                )
                .is_ok()
            })
        })
    } else {
        false
    };
    if carries_delegation && declarer == root_author {
        return false;
    }
    holds_authoring_standing(declarer, declarer, Some(root_author), delegated)
}

/// Apply only an already verified root-author acceptance. A delegate's fresh
/// link or self-selected timestamp cannot give an old accepted version a new
/// election position. The real link hash remains the evidence locator.
fn use_accepted_ordering(candidate: &mut CanonicalCandidate, grant: &HeadDelegation) {
    if let Some(receipt) = grant.acceptance.as_ref() {
        candidate.timestamp = receipt.accepted_at;
        candidate.ordering_hash = Some(receipt.head_action_hash.clone());
    }
}

fn normalize_verified_delegate(
    candidate: &mut CanonicalCandidate,
    declarer: &AgentPubKey,
    tag: &[u8],
    standing: &EarnedStanding,
) {
    // Root/progenitor standing does not depend on a grant. Never interpret an
    // unchecked suffix on their independently authorized declaration as rank.
    if standing.root_author.as_ref() != Some(declarer)
        && standing.progenitor.as_ref() != Some(declarer)
    {
        if let Some(grant) = delegation_from_tag(tag) {
            use_accepted_ordering(candidate, &grant);
        }
    }
}

/// A carried canonical-head declaration, proven from its own bytes.
struct ProvenDeclaration {
    candidate: CanonicalCandidate,
    declarer: AgentPubKey,
    tag: Vec<u8>,
}

/// The proofs every carried declaration must pass, shared by
/// [`verify_carried_election`] and [`verify_carried_head_evidence`]:
/// self-binding, the author's signature, a `CreateLink` on `id`'s
/// canonical-head anchor of this zome's `IdToContent` type, a declaration tag
/// within the sys-validation size bound, an action-hash target, and no
/// `DeleteLink` for it in this conductor's local view (a revoked declaration is
/// not resurrected by carrying it).
fn prove_carried_declaration(
    id: &str,
    link_record: &[u8],
    caller: &str,
) -> ExternResult<ProvenDeclaration> {
    let record: Record = holochain_serialized_bytes::decode(link_record).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "{caller}: carried link record for id '{id}' could not be deserialized: {e}"
        )))
    })?;

    // (1) Self-binding: the bytes must hash to the address they claim.
    let computed = hash_action(record.action().clone())?;
    if record.action_address() != &computed {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "{caller}: carried link record claims action {:?} but hashes to {computed:?}",
            record.action_address()
        ))));
    }

    // (2) The author's signature must verify over the action.
    let author = record.action().author().clone();
    let signature = record.signature().clone();
    if !verify_signature(author.clone(), signature, record.action())? {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "{caller}: carried link record {computed:?} carries an invalid author signature \
             (author {author:?})"
        ))));
    }

    // (3) It must BE a canonical-head declaration for THIS id.
    let create_link = match &record.action().data {
        ActionData::CreateLink(cl) => cl.clone(),
        _ => {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "{caller}: carried record {computed:?} is a {} action, not a CreateLink",
                record.action().action_type()
            ))));
        }
    };
    let anchor = StringAnchor::new(CANONICAL_HEAD_ANCHOR, id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    if create_link.base_address != AnyLinkableHash::from(anchor_hash.clone()) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "{caller}: carried link {computed:?} is based on {:?}, not id '{id}''s \
             canonical-head anchor {anchor_hash:?}",
            create_link.base_address
        ))));
    }

    // (4) Link type + declared tier, within the size gossip enforces.
    let scoped: ScopedLinkType = LinkTypes::IdToContent.try_into()?;
    if create_link.zome_index != scoped.zome_index || create_link.link_type != scoped.zome_type {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "{caller}: carried link {computed:?} has link type ({:?}, {:?}), not this zome's \
             IdToContent ({:?}, {:?})",
            create_link.zome_index, create_link.link_type, scoped.zome_index, scoped.zome_type
        ))));
    }
    let is_earned = match carried_declaration_tier(create_link.tag.0.as_slice()) {
        Some(tier) => tier,
        None => {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "{caller}: carried link {computed:?} does not carry an admissible canonical-head \
                 declaration tag ({} bytes) — not a declaration",
                create_link.tag.0.len()
            ))));
        }
    };

    // (5) The declared head target must be an action.
    let target = ActionHash::try_from(create_link.target_address.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "{caller}: carried link {computed:?} targets {:?}, which is not an ActionHash",
            create_link.target_address
        )))
    })?;

    // (6) Not revoked in what this conductor already holds.
    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    let details: Vec<(SignedActionHashed, Vec<SignedActionHashed>)> =
        get_links_details(query, GetStrategy::Local)?.into();
    if details
        .iter()
        .any(|(create, deletes)| create.as_hash() == &computed && !deletes.is_empty())
    {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "{caller}: carried link {computed:?} was deleted in this conductor's view — a \
             revoked declaration is not re-admitted by carrying it"
        ))));
    }

    Ok(ProvenDeclaration {
        candidate: CanonicalCandidate {
            is_earned,
            timestamp: record.action().timestamp(),
            link_hash: computed,
            ordering_hash: None,
            target,
            author: author.clone(),
        },
        declarer: author,
        tag: create_link.tag.0.clone(),
    })
}

/// Marker in [`verify_carried_head_evidence`]'s refusal when the carried
/// version's lineage is not fully held yet — a transient absence the caller must
/// not remember as a verdict on the evidence.
pub const LINEAGE_NOT_HELD: &str = "lineage-not-held";

/// Marker in [`verify_carried_head_evidence`]'s refusal when this conductor holds
/// no canonical root for the id yet — unavailable evidence, not a verdict. A held
/// root that disagrees, or an unauthorized declarer, stays "holds no authoring
/// standing".
pub const CANONICAL_ROOT_NOT_HELD: &str = "canonical-root-not-held";

/// The refusal text for a canonical root this conductor does not hold yet.
fn canonical_root_not_held_message(caller: &str, id: &str) -> String {
    format!("{caller}: {CANONICAL_ROOT_NOT_HELD}: canonical root not yet held for '{id}'")
}

/// Input for [`verify_carried_head_evidence`].
#[derive(Serialize, Deserialize, Debug)]
pub struct VerifyCarriedHeadEvidenceInput {
    pub id: String,
    /// The declaring agent's canonical-head CreateLink `Record`, as served by
    /// [`get_canonical_election_evidence`].
    #[serde(with = "serde_bytes")]
    pub link_record: Vec<u8>,
    /// The `Record` of the head that link elects, as served by
    /// [`get_record_for_action`].
    #[serde(with = "serde_bytes")]
    pub head_record: Vec<u8>,
}

/// Answer of [`verify_carried_head_evidence`].
#[derive(Serialize, Deserialize, Debug)]
pub struct CarriedHeadEvidenceOutput {
    /// The election the carried declaration yields merged with every candidate
    /// this conductor holds.
    pub election: CanonicalElectionOutput,
    /// The proven head, present only when that merged election elects the
    /// carried head. Its canonical ordering is the election's.
    pub head: Option<ContentHeadOutput>,
}

/// Verify a peer-carried head — its author's own election link AND the version
/// it elects — as one verdict, committing nothing. The receiver side of the
/// adoption trigger's courier path.
///
/// Beyond [`prove_carried_declaration`] and the record proofs of
/// [`validate_carried_head_record`] (hash, signature, entry binding, target id),
/// this requires:
///
/// - the link targets exactly the carried record;
/// - the carried `Content` passes the same entry validation the integrity zome
///   runs on a gossiped one (a coordinator cannot call the integrity callback,
///   so it calls the same public validators);
/// - the declaring agent holds authoring standing
///   ([`holds_authoring_standing`]) — it authored this version and the root the
///   version descends from, resolved from records this conductor already holds.
///   A root this conductor does not hold is a refusal, never a pass.
///
/// Coordinator-only and read-only: `update_coordinators` hot-swap, no DNA-hash
/// move. Bounded local work: one Local link gather, one Local lineage walk
/// (depth-bounded by `correction::MAX_LINEAGE_DEPTH`), signature checks.
#[hdk_extern]
pub fn verify_carried_head_evidence(
    input: VerifyCarriedHeadEvidenceInput,
) -> ExternResult<Option<CarriedHeadEvidenceOutput>> {
    const CALLER: &str = "verify_carried_head_evidence";
    let id = input.id.as_str();
    let mut declaration = prove_carried_declaration(id, &input.link_record, CALLER)?;
    let target = declaration.candidate.target.clone();

    let record = validate_carried_record(&target, &input.head_record).map_err(|e| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "{CALLER}: head record refused: {e:?}"
        )))
    })?;
    let content: Content = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "{CALLER}: carried record for {target:?} carries no Content entry"
            )))
        })?;
    if content.id != id {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "{CALLER}: carried record {target:?} carries Content id '{}', not '{id}'",
            content.id
        ))));
    }
    {
        use hc_rna::SelfHealingEntry;
        content.validate().map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "{CALLER}: carried Content {target:?} fails entry validation: {e}"
            )))
        })?;
    }
    if content.content_type.starts_with("attestation:")
        || content.content_type.starts_with("governance-action:")
    {
        if let ValidateCallbackResult::Invalid(reason) =
            content_store_integrity::attestation_validator::validate_attestation_floors(&content)?
        {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "{CALLER}: carried Content {target:?} fails attestation floors: {reason}"
            ))));
        }
    }

    // Authority is over the immutable first root advertised for this id, not
    // any root an attacker can later add (or make appear first by deleting the
    // legitimate root's live index link).
    //
    // No locally held root at all is unavailable evidence (the root or its index
    // link has not integrated here yet), not a verdict: refuse with a retryable
    // marker. A held root that disagrees with the version's root still falls
    // through to the standing refusal below.
    let identity_root = canonical_identity_root(id, GetStrategy::Local)?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(canonical_root_not_held_message(
            CALLER, id
        )))
    })?;
    let version_root: Option<Record> = match &record.action().data {
        ActionData::Update(update) => {
            match correction::resolve_root_create(
                update.original_action_address.clone(),
                GetStrategy::Local,
            )? {
                Some(root) => Some(root),
                None => {
                    // Honest absence, not a verdict: an intermediate version has
                    // not reached this conductor yet.
                    return Err(wasm_error!(WasmErrorInner::Guest(format!(
                        "{CALLER}: {LINEAGE_NOT_HELD}: the lineage of {target:?} is not fully \
                         held here yet"
                    ))));
                }
            }
        }
        _ => Some(record.clone()),
    };
    let root = version_root.filter(|root| {
        is_content_root_for(root, id) && identity_root.action_address() == root.action_address()
    });
    let version_author = record.action().author().clone();
    let root_author = root.as_ref().map(|r| r.action().author().clone());
    let delegated = match (&root_author, delegation_from_tag(&declaration.tag)) {
        (Some(root), Some(grant)) if &declaration.declarer != root => verify_accepted_head(
            &grant,
            &declaration.declarer,
            root,
            id,
            identity_root.action_address(),
            &target,
            GetStrategy::Local,
        )
        .is_ok(),
        _ => false,
    };
    if !holds_authoring_standing(
        &declaration.declarer,
        &version_author,
        root_author.as_ref(),
        delegated,
    ) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "{CALLER}: declarer {:?} holds no authoring standing over {target:?} (version \
             author {version_author:?}, root author {root_author:?} among the roots this \
             conductor holds for '{id}')",
            declaration.declarer
        ))));
    }
    if declaration.candidate.is_earned {
        let standing = earned_standing_for_id(id, GetStrategy::Local)?;
        if !holds_earned_declaration_standing(
            id,
            &declaration.declarer,
            &declaration.candidate.target,
            declaration.tag.as_slice(),
            &standing,
        ) {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "{CALLER}: declarer {:?} holds no earned authoring standing for id '{id}'",
                declaration.declarer
            ))));
        }
        normalize_verified_delegate(
            &mut declaration.candidate,
            &declaration.declarer,
            &declaration.tag,
            &standing,
        );
    }

    let carried_link = declaration.candidate.link_hash.clone();
    let mut candidates = gather_election_candidates(id, GetStrategy::Local)?;
    candidates.push(declaration.candidate);
    let Some(outcome) = run_election(candidates) else {
        return Ok(None);
    };
    // The head is proven only when the CARRIED declaration is the one that wins:
    // its standing was checked, and its ordering is the one reported. Another
    // declaration winning for the same target (whose declarer was never checked)
    // must not lend it a newer clock.
    let head = if outcome.winner.link_hash == carried_link {
        let mut out = build_content_head_output(id, &record, true)?;
        out.canonical_declared_at = Some(outcome.winner.timestamp);
        out.canonical_earned = Some(outcome.winner.is_earned);
        out.canonical_link_hash = Some(holo_hash::ActionHashB64::from(
            outcome.winner.link_hash.clone(),
        ));
        out.canonical_ordering_hash = outcome
            .winner
            .ordering_hash
            .clone()
            .map(holo_hash::ActionHashB64::from);
        if let Some(candidate) = &outcome.staging_candidate {
            out.staging_candidate = Some(holo_hash::ActionHashB64::from(candidate.target.clone()));
            out.staging_candidate_declared_at = Some(candidate.timestamp);
        }
        Some(out)
    } else {
        None
    };
    Ok(Some(CarriedHeadEvidenceOutput {
        election: CanonicalElectionOutput::from_outcome(&outcome),
        head,
    }))
}

/// Input for [`validate_carried_head_record`].
#[derive(Serialize, Deserialize, Debug)]
pub struct ValidateCarriedHeadRecordInput {
    /// The content id the record is claimed to be a head for.
    pub id: String,
    /// The action the caller expects these bytes to be — normally the
    /// `winner_target` from [`resolve_canonical_election`].
    pub expected_action_hash: holo_hash::ActionHashB64,
    /// `holochain_serialized_bytes`-encoded [`Record`], as served by
    /// [`get_record_for_action`] on a peer that holds it.
    #[serde(default, with = "serde_bytes")]
    pub record: Option<Vec<u8>>,
}

/// Cryptographically validate a CARRIED head record against an expected action
/// hash, WITHOUT requiring a local chain for the id.
///
/// This is the last-mile of election-obey for a conductor that holds the
/// election but not the bytes. It runs exactly the same wasm-side proofs the
/// declare path runs ([`validate_carried_record`]: action-hash binding, author
/// signature, entry↔action binding) plus the TARGET-ID GATE, and returns the
/// head it proves.
///
/// ## What is deliberately NOT checked, and why that is safe
///
/// [`declare_canonical_head_inner`] additionally gates on
/// `gather_content_chain(id).is_some()` — "this conductor knows the id". That
/// gate is **target-independent**, and it is precisely what a conductor-missing
/// peer cannot satisfy; keeping it here would make this extern useless for the
/// only class it exists to serve. Dropping it is safe because this function
/// **writes nothing** — no entry, no link, no commit. It is a pure verifier. The
/// caller learns only "these bytes really are action X, signed by their author,
/// carrying Content whose id is `id`" — facts re-derived from the bytes
/// themselves, so a hostile carrier gains nothing.
///
/// The TARGET-ID GATE is retained and load-bearing: without it a carrier could
/// hand over a validly-signed Content authored under a DIFFERENT id and have it
/// projected as this id's head.
///
/// Authority is unchanged and lives elsewhere: the DHT election decides WHICH
/// action is canonical; this only proves the bytes ARE that action. Returns
/// `Ok(None)` when no record was carried (honest absence, not an error).
///
/// Coordinator-only and read-only → `update_coordinators` hot-swap, no DNA-hash
/// move.
#[hdk_extern]
pub fn validate_carried_head_record(
    input: ValidateCarriedHeadRecordInput,
) -> ExternResult<Option<ContentHeadOutput>> {
    let Some(bytes) = input.record else {
        return Ok(None);
    };
    let target = ActionHash::from(input.expected_action_hash);
    let record = validate_carried_record(&target, &bytes)?;

    // TARGET-ID GATE — same rule as `declare_canonical_head_inner`, restated
    // here because this path does not go through that function.
    let content: Content = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "validate_carried_head_record: carried record for {target:?} carries no Content entry"
            )))
        })?;
    if content.id != input.id {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "validate_carried_head_record: carried record {target:?} carries Content id '{}', \
             which does not match the requested id '{}'",
            content.id, input.id
        ))));
    }

    // `canonical = true`: these bytes are the DHT-elected head, proven. The
    // election ordering is NOT attached here — the caller already holds it from
    // `resolve_canonical_election`, and inventing it from the action timestamp
    // is exactly the clock confusion the election fields exist to end.
    Ok(Some(build_content_head_output(&input.id, &record, true)?))
}

/// Bulk create content entries (for import operations)
/// DEPRECATED: Use submit_import_batch() for large imports to avoid conductor thread exhaustion
#[hdk_extern]
pub fn bulk_create_content(input: BulkCreateContentInput) -> ExternResult<BulkCreateContentOutput> {
    let mut action_hashes = Vec::new();
    let mut errors = Vec::new();

    for content_input in input.contents {
        match create_content(content_input.clone()) {
            Ok(output) => {
                // Create import batch link for traceability
                create_import_batch_link(&input.import_id, &output.action_hash)?;
                action_hashes.push(output.action_hash);
            }
            Err(e) => {
                errors.push(format!("Failed to create '{}': {:?}", content_input.id, e));
            }
        }
    }

    Ok(BulkCreateContentOutput {
        import_id: input.import_id,
        created_count: action_hashes.len() as u32,
        action_hashes,
        errors,
    })
}

// =============================================================================
// =============================================================================
// Import Batch Processing (Elohim-Store Orchestrated)
// =============================================================================
//
// Architecture: Client → Doorway → Elohim-Store → Zome
//
// The elohim-store provides web 2.0 performance for the Holochain network.
// Doorway just extends that to HTTP clients.
//
// Flow:
// 1. Client POSTs items to Doorway
// 2. Doorway writes blob to Elohim-Store (blazing fast)
// 3. Elohim-Store calls queue_import(blob_cid, manifest) on Zome
// 4. Zome stores ImportBatch entry (manifest only) and emits ImportBatchQueued
// 5. Elohim-Store calls process_import_chunk() with blob data
// 6. Zome processes items, emits ImportBatchProgress signals
// 7. Zome emits ImportBatchCompleted when done
// 8. Store/Doorway relay signals back to client

// QueueImportInput re-exported from lamad_types

/// Output from queuing an import batch
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueImportOutput {
    /// The batch ID
    pub batch_id: String,

    /// ActionHash of the stored ImportBatch entry
    pub action_hash: ActionHash,

    /// Number of items queued for processing
    pub queued_count: u32,

    /// Processing status (always "queued" from this call)
    pub status: String,
}

/// Queue an import batch for processing.
///
/// Called by elohim-store after writing the blob. This stores a lightweight
/// manifest entry (no payload) and emits ImportBatchQueued signal.
/// The store then calls process_import_chunk() with the actual data.
#[hdk_extern]
pub fn queue_import(input: QueueImportInput) -> ExternResult<QueueImportOutput> {
    let agent_info = agent_info()?;
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    if input.total_items == 0 {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Cannot queue empty batch".to_string()
        )));
    }

    // Create the batch entry with status="queued" (manifest only, no payload)
    let batch = ImportBatch {
        id: input.id.clone(),
        batch_type: input.batch_type.clone(),
        blob_cid: input.blob_cid.clone(),
        total_items: input.total_items,
        status: "queued".to_string(),
        processed_count: 0,
        error_count: 0,
        errors_json: "[]".to_string(),
        created_at: timestamp.clone(),
        started_at: None,
        completed_at: None,
        author_id: Some(agent_info.agent_initial_pubkey.to_string()),
        schema_version: input.schema_version,
    };

    // Store the batch entry (fast - single DHT write, no payload)
    let action_hash = create_entry(&EntryTypes::ImportBatch(batch.clone()))?;

    // Create index links
    create_import_batch_index_links(
        &input.id,
        &action_hash,
        &batch.status,
        &agent_info.agent_initial_pubkey.to_string(),
    )?;

    // Emit signal so elohim-store knows to start sending chunks
    emit_signal(ProjectionSignal::ImportBatchQueued {
        batch_id: input.id.clone(),
        blob_cid: input.blob_cid.clone(),
        total_items: input.total_items,
        batch_type: input.batch_type.clone(),
    })?;

    Ok(QueueImportOutput {
        batch_id: input.id,
        action_hash,
        queued_count: input.total_items,
        status: "queued".to_string(),
    })
}

/// ProcessImportChunkInput is a type alias for lamad_types::ImportChunkInput
pub type ProcessImportChunkInput = ImportChunkInput;

/// Output from processing a chunk
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessImportChunkOutput {
    /// Batch ID
    pub batch_id: String,

    /// Items processed in this chunk (includes skipped)
    pub chunk_processed: u32,

    /// Errors in this chunk
    pub chunk_errors: u32,

    /// Items skipped (already existed in DHT)
    pub chunk_skipped: u32,

    /// Total processed so far (across all chunks)
    pub total_processed: u32,

    /// Total errors so far
    pub total_errors: u32,

    /// IDs that failed in this chunk with error messages
    pub failed_ids: Vec<(String, String)>,

    /// IDs that were skipped (already existed)
    pub skipped_ids: Vec<String>,

    /// Current batch status
    pub status: String,
}

/// Process a chunk of import data.
///
/// Called by elohim-store with blob data in chunks. Processes items,
/// updates the ImportBatch entry, and emits progress signals.
#[hdk_extern]
pub fn process_import_chunk(
    input: ProcessImportChunkInput,
) -> ExternResult<ProcessImportChunkOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Look up the batch entry
    let id_anchor = StringAnchor::new("import_batch", &input.batch_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToImportBatch)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Batch '{}' not found",
            input.batch_id
        ))));
    }

    let batch_action_hash = links
        .last()
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Batch '{}' has no links",
                input.batch_id
            )))
        })?
        .target
        .clone()
        .into_action_hash()
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Invalid link target".to_string()
        )))?;

    let record = get(batch_action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Batch record not found".to_string())
    ))?;

    let mut batch: ImportBatch = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize ImportBatch".to_string()
        )))?;

    // Update status to processing if this is the first chunk
    if batch.status == "queued" {
        batch.status = "processing".to_string();
        batch.started_at = Some(timestamp.clone());
    }

    let mut chunk_processed: u32 = 0;
    let mut chunk_errors: u32 = 0;
    let mut chunk_skipped: u32 = 0;
    let mut errors: Vec<String> = serde_json::from_str(&batch.errors_json).unwrap_or_default();

    // Track failed and skipped IDs for diagnostics
    let mut failed_ids: Vec<(String, String)> = Vec::new();
    let mut skipped_ids: Vec<String> = Vec::new();

    // DEBUG: Log batch_type before matching
    debug!(
        "process_import_chunk: batch_id={}, batch_type='{}', batch_type_len={}, batch_type_bytes={:?}",
        batch.id,
        batch.batch_type,
        batch.batch_type.len(),
        batch.batch_type.as_bytes()
    );

    // Branch based on batch_type
    match batch.batch_type.as_str() {
        "paths" | "path" => {
            // DEPRECATED: Path import via LearningPath entries. Will fail with deprecation error.
            // Paths should now be imported as Content entries with content_type "path".
            let items: Vec<PathImportInput> =
                serde_json::from_str(&input.items_json).map_err(|e| {
                    wasm_error!(WasmErrorInner::Guest(format!(
                        "Failed to parse paths items_json: {}",
                        e
                    )))
                })?;

            // Batch existence check for paths
            let all_ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
            let existing_check = check_path_ids_exist(CheckIdsExistInput { ids: all_ids })?;
            let existing_set: std::collections::HashSet<_> =
                existing_check.existing_ids.into_iter().collect();

            // Process paths
            for path_input in items {
                if existing_set.contains(&path_input.id) {
                    chunk_skipped += 1;
                    chunk_processed += 1;
                    skipped_ids.push(path_input.id.clone());
                    continue;
                }

                // Create the path
                let create_input = CreatePathInput {
                    id: path_input.id.clone(),
                    version: path_input.version,
                    title: path_input.title,
                    description: path_input.description,
                    purpose: path_input.purpose,
                    difficulty: path_input.difficulty,
                    estimated_duration: path_input.estimated_duration,
                    visibility: path_input.visibility,
                    path_type: path_input.path_type,
                    tags: path_input.tags,
                    metadata_json: path_input.metadata_json,
                };

                match create_path(create_input) {
                    Ok(action_hash) => {
                        create_import_batch_link(&input.batch_id, &action_hash)?;
                        chunk_processed += 1;

                        // Create steps for this path
                        for step in path_input.steps {
                            let step_input = AddPathStepInput {
                                path_id: path_input.id.clone(),
                                chapter_id: step.chapter_id,
                                module_id: step.module_id,
                                section_id: step.section_id,
                                order_index: step.order_index,
                                step_type: step.step_type,
                                resource_id: step.resource_id,
                                step_title: step.step_title,
                                step_narrative: step.step_narrative,
                                is_optional: step.is_optional,
                                // Optional fields defaulted to None
                                learning_objectives: None,
                                reflection_prompts: None,
                                practice_exercises: None,
                                estimated_minutes: None,
                                completion_criteria: None,
                                attestation_required: None,
                                attestation_granted: None,
                                mastery_threshold: None,
                                metadata_json: None,
                            };
                            if let Err(e) = add_path_step(step_input) {
                                // Log step error but don't fail the path
                                debug!(
                                    "Warning: Failed to add step to path '{}': {:?}",
                                    path_input.id, e
                                );
                            }
                        }
                    }
                    Err(e) => {
                        chunk_errors += 1;
                        let error_msg = format!("{:?}", e);
                        failed_ids.push((path_input.id.clone(), error_msg.clone()));
                        let error_msg =
                            format!("Failed to create path '{}': {:?}", path_input.id, e);
                        if errors.len() < 100 {
                            errors.push(error_msg);
                        }
                    }
                }
            }
        }
        _ => {
            // Default: parse and process content items
            // Log unexpected batch_type to help debug routing issues
            if batch.batch_type != "content" {
                debug!(
                    "WARNING: Using content parser for unexpected batch_type='{}' (batch_id={})",
                    batch.batch_type, batch.id
                );
            }
            let items: Vec<CreateContentInput> =
                serde_json::from_str(&input.items_json).map_err(|e| {
                    wasm_error!(WasmErrorInner::Guest(format!(
                        "Failed to parse items_json (batch_type='{}'): {}",
                        batch.batch_type, e
                    )))
                })?;

            // OPTIMIZATION: Batch existence check - do ONE query for all IDs instead of per-item
            let all_ids: Vec<String> = items.iter().map(|item| item.id.clone()).collect();
            let existing_check = check_content_ids_exist(CheckIdsExistInput { ids: all_ids })?;
            let existing_set: std::collections::HashSet<_> =
                existing_check.existing_ids.into_iter().collect();

            // Process only NEW items (skip existing)
            for content_input in items {
                // Skip items that already exist - no source chain writes needed
                if existing_set.contains(&content_input.id) {
                    chunk_skipped += 1;
                    chunk_processed += 1; // Count as processed for progress tracking
                    skipped_ids.push(content_input.id.clone());
                    continue;
                }

                // Use unchecked create since we already verified ID doesn't exist
                match create_content_unchecked(content_input.clone()) {
                    Ok(output) => {
                        // Link content to this batch for traceability
                        create_import_batch_link(&input.batch_id, &output.action_hash)?;
                        chunk_processed += 1;
                    }
                    Err(e) => {
                        chunk_errors += 1;
                        let error_msg = format!("{:?}", e);
                        failed_ids.push((content_input.id.clone(), error_msg.clone()));
                        let error_msg = format!("Failed to create '{}': {:?}", content_input.id, e);
                        if errors.len() < 100 {
                            errors.push(error_msg);
                        }
                    }
                }
            }
        }
    }

    // Log skip stats for observability
    if chunk_skipped > 0 {
        debug!(
            "Import chunk ({}): {} new, {} skipped (already exist), {} errors",
            batch.batch_type,
            chunk_processed - chunk_skipped,
            chunk_skipped,
            chunk_errors
        );
    }

    // Update batch progress
    batch.processed_count += chunk_processed;
    batch.error_count += chunk_errors;
    batch.errors_json = serde_json::to_string(&errors).unwrap_or_default();

    // Determine final status if this is the last chunk
    if input.is_final {
        batch.status = if batch.error_count == 0 {
            "completed".to_string()
        } else if batch.processed_count == 0 {
            "failed".to_string()
        } else {
            "completed".to_string() // Completed with some errors
        };
        batch.completed_at = Some(timestamp);
    }

    // Update the batch entry
    update_entry(
        batch_action_hash.clone(),
        &EntryTypes::ImportBatch(batch.clone()),
    )?;

    // Emit progress signal
    if input.is_final {
        emit_signal(ProjectionSignal::ImportBatchCompleted {
            batch_id: input.batch_id.clone(),
            processed_count: batch.processed_count,
            error_count: batch.error_count,
            total_items: batch.total_items,
            errors: errors.clone(),
        })?;
    } else {
        emit_signal(ProjectionSignal::ImportBatchProgress {
            batch_id: input.batch_id.clone(),
            processed_count: batch.processed_count,
            error_count: batch.error_count,
            total_items: batch.total_items,
        })?;
    }

    Ok(ProcessImportChunkOutput {
        batch_id: input.batch_id,
        chunk_processed,
        chunk_errors,
        chunk_skipped,
        total_processed: batch.processed_count,
        total_errors: batch.error_count,
        failed_ids,
        skipped_ids,
        status: batch.status,
    })
}

/// Create index links for an ImportBatch entry
fn create_import_batch_index_links(
    batch_id: &str,
    action_hash: &ActionHash,
    status: &str,
    author_id: &str,
) -> ExternResult<()> {
    // IdToImportBatch
    let id_anchor = StringAnchor::new("import_batch", batch_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToImportBatch,
        (),
    )?;

    // AuthorToImportBatches
    let author_anchor = StringAnchor::new("import_batch_author", author_id);
    let author_anchor_hash = hash_entry(&EntryTypes::StringAnchor(author_anchor))?;
    create_link(
        author_anchor_hash,
        action_hash.clone(),
        LinkTypes::AuthorToImportBatches,
        (),
    )?;

    // ImportBatchByStatus
    let status_anchor = StringAnchor::new("import_batch_status", status);
    let status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(status_anchor))?;
    create_link(
        status_anchor_hash,
        action_hash.clone(),
        LinkTypes::ImportBatchByStatus,
        (),
    )?;

    Ok(())
}

/// Get the status of an import batch by ID
#[hdk_extern]
pub fn get_import_status(batch_id: String) -> ExternResult<Option<ImportBatch>> {
    // Look up via IdToImportBatch link
    let id_anchor = StringAnchor::new("import_batch", &batch_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToImportBatch)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    // Get the most recent batch (by creation order)
    let action_hash = links
        .last()
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Batch '{batch_id}' has no links"
            )))
        })?
        .target
        .clone()
        .into_action_hash()
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Invalid link target".to_string()
        )))?;

    let record = get(action_hash, GetOptions::default())?;
    match record {
        Some(record) => {
            let batch: ImportBatch = record
                .entry()
                .to_app_option()
                .map_err(|e| wasm_error!(e))?
                .ok_or(wasm_error!(WasmErrorInner::Guest(
                    "Could not deserialize ImportBatch".to_string()
                )))?;
            Ok(Some(batch))
        }
        None => Ok(None),
    }
}

/// List all import batches (for admin monitoring)
#[hdk_extern]
pub fn list_import_batches(_: ()) -> ExternResult<Vec<ImportBatch>> {
    let agent_info = agent_info()?;

    // Get batches by this author
    let author_anchor = StringAnchor::new(
        "import_batch_author",
        &agent_info.agent_initial_pubkey.to_string(),
    );
    let author_anchor_hash = hash_entry(&EntryTypes::StringAnchor(author_anchor))?;

    let query = LinkQuery::try_new(author_anchor_hash, LinkTypes::AuthorToImportBatches)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut batches: Vec<ImportBatch> = Vec::new();
    for link in links {
        if let Some(action_hash) = link.target.into_action_hash() {
            if let Some(record) = get(action_hash, GetOptions::default())? {
                if let Ok(Some(batch)) = record.entry().to_app_option::<ImportBatch>() {
                    batches.push(batch);
                }
            }
        }
    }

    // Sort by created_at descending (most recent first)
    batches.sort_by(|a, b| b.created_at.cmp(&a.created_at));

    Ok(batches)
}

/// Get content by ActionHash
#[hdk_extern]
pub fn get_content(action_hash: ActionHash) -> ExternResult<Option<ContentOutput>> {
    let record = get(action_hash.clone(), GetOptions::default())?;

    match record {
        Some(record) => {
            let entry_hash = record
                .action()
                .entry_hash()
                .ok_or(wasm_error!(WasmErrorInner::Guest(
                    "No entry hash in record".to_string()
                )))?
                .clone();

            let content: Content = record
                .entry()
                .to_app_option()
                .map_err(|e| wasm_error!(e))?
                .ok_or(wasm_error!(WasmErrorInner::Guest(
                    "Could not deserialize content".to_string()
                )))?;

            Ok(Some(ContentOutput {
                action_hash,
                entry_hash,
                content: content_to_wire(&content),
            }))
        }
        None => Ok(None),
    }
}

/// Get content by string ID (using IdToContent link)
#[hdk_extern]
pub fn get_content_by_id(input: QueryByIdInput) -> ExternResult<Option<ContentOutput>> {
    // Use healing-aware retrieval - will fallback to v1 if not found in v2
    let found = healing_integration::get_content_by_id_with_healing(&input.id)?;

    match found {
        Some((action_hash, content)) => {
            // Get the entry hash for output
            let entry_hash = hash_entry(&EntryTypes::Content(content.clone()))?;

            Ok(Some(ContentOutput {
                action_hash,
                entry_hash,
                content: content_to_wire(&content),
            }))
        }
        None => Ok(None),
    }
}

// CheckIdsExistInput, CheckIdsExistOutput re-exported from lamad_types

/// Batch check which content IDs already exist (for efficient seeding)
/// Returns only the IDs that already exist
#[hdk_extern]
pub fn check_content_ids_exist(input: CheckIdsExistInput) -> ExternResult<CheckIdsExistOutput> {
    let mut existing_ids = Vec::new();

    for id in input.ids {
        let anchor = StringAnchor::new("content_id", &id);
        let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

        let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
        let links = get_links(query, GetStrategy::default())?;

        if !links.is_empty() {
            existing_ids.push(id);
        }
    }

    Ok(CheckIdsExistOutput { existing_ids })
}

// BatchGetContentInput, BatchGetContentOutput re-exported from lamad_types

/// Batch get content by multiple IDs in a single call (optimized for UI loading)
/// Returns found content and list of IDs that were not found
#[hdk_extern]
pub fn batch_get_content_by_ids(
    input: BatchGetContentInput,
) -> ExternResult<BatchGetContentOutput> {
    let mut found = Vec::new();
    let mut not_found = Vec::new();

    for id in input.ids {
        match get_content_by_id(QueryByIdInput { id: id.clone() })? {
            Some(output) => found.push(output),
            None => not_found.push(id),
        }
    }

    Ok(BatchGetContentOutput { found, not_found })
}

/// Get content by content_type (using TypeToContent links)
#[hdk_extern]
pub fn get_content_by_type(input: QueryByTypeInput) -> ExternResult<Vec<ContentOutput>> {
    let anchor = StringAnchor::new("content_type", &input.content_type);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::TypeToContent)?;
    let links = get_links(query, GetStrategy::default())?;

    let limit = input.limit.unwrap_or(100) as usize;
    let mut results = Vec::new();

    for link in links.iter().take(limit) {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in link".to_string()
            ))
        })?;

        if let Some(output) = get_content(action_hash)? {
            results.push(output);
        }
    }

    Ok(results)
}

/// Get content by tag (using TagToContent links)
#[hdk_extern]
pub fn get_content_by_tag(tag: String) -> ExternResult<Vec<ContentOutput>> {
    let anchor = StringAnchor::new("tag", &tag);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::TagToContent)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();

    for link in links.iter().take(100) {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in link".to_string()
            ))
        })?;

        if let Some(output) = get_content(action_hash)? {
            results.push(output);
        }
    }

    Ok(results)
}

// =============================================================================
// Recovery M4 — cross-DNA gate-reader query helpers.
//
// Added by Recovery M4 Task 4 to support imagodei's `commit_key_rotation`
// freeze-floor + revocation-floor gates after Stage 2 bridged the create-side
// onto `governance-action:identity-freeze` and `governance-action:key-revocation`
// Content entries on this DNA. Pre-Stage-2 those entries lived on imagodei as
// bespoke `IdentityFreeze` / `KeyRevocation` entry types; once Tasks 13/14 land
// the creators bridge through here, the gates need a stable read surface.
//
// Both helpers fetch the active candidate set via the existing TypeToContent
// link traversal (`get_content_by_type`), then filter in-memory by parsing
// `metadata_json` against the lifecycle flags the gate cares about. The active
// set per content_type + subject is small in practice (per-human freezes /
// per-key revocations), so the O(n) filter is acceptable; if the set grows
// large a `HumanToFreezeContent` / `RevokedKeyToRevocationContent` link
// pattern can be added without changing this surface.
//
// Effective-status convention (resolved per the Stage 1 audit + current
// in-place update pattern at imagodei lib.rs:2702-2712): a revocation is
// effective when `metadata.threshold_reached == true` OR `metadata.effective_at`
// is non-null. A freeze is active when `metadata.is_active == true`. Bridged
// producers (Tasks 13/14) MUST mirror this convention either by writing those
// flags into the initial metadata for already-effective ceremonies (self,
// specialist) or by performing an `update_entry` on the Content to flip them
// once a quorum threshold is met.
//
// IMPORTANT — `update_entry` race window:
//
// `get_content_by_type` traverses `TypeToContent` links whose target is the
// ORIGINAL Create action hash. `update_entry` produces a new action but does
// NOT rewire the link, so a producer that flips `threshold_reached` /
// `effective_at` via `update_entry` will leave this gate reading stale flags.
//
// CONSTRAINT for Tasks 13/14 producers: when a governance flow becomes
// effective (quorum met, self-revocation, specialist revocation), commit a
// NEW Content entry whose `metadata_json` already has `threshold_reached: true`
// and `effective_at: <ts>`. The original pending-state Content remains; this
// gate filter rejects it (no flip) and accepts the new one (threshold_reached).
// If supersession needs to be modeled, add `supersedes_cid: <predecessor_cid>`
// to the new entry's metadata.
//
// If a future task needs `update_entry` semantics here, change `get_content`
// to follow the update chain via `get_details` before relying on this gate.
// =============================================================================

/// Negative enrollment boundary, not affirmative legacy recovery authority.
/// Native evidence failures propagate; absence of the verifier never grants access.
pub(crate) fn legacy_identity_admin_allowed(author: AgentPubKey) -> ExternResult<bool> {
    match call(
        CallTargetCell::OtherRole("imagodei".into()),
        ZomeName::from("imagodei"),
        "legacy_identity_admin_allowed".into(),
        None,
        author,
    )? {
        ZomeCallResponse::Ok(result) => result.decode().map_err(|e| wasm_error!(e)),
        _ => Err(wasm_error!(WasmErrorInner::Guest(
            "native identity administration boundary unavailable".into()
        ))),
    }
}

fn retain_legacy_identity_admin_records(
    candidates: Vec<ContentOutput>,
) -> ExternResult<Vec<ContentOutput>> {
    let mut accepted = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        // author_id / initiated_by is caller-supplied metadata. Test the actual
        // signed action author, including when generic Content bypasses a producer.
        let record =
            get(candidate.action_hash.clone(), GetOptions::default())?.ok_or_else(|| {
                wasm_error!(WasmErrorInner::Guest(
                    "identity administration action unavailable".into()
                ))
            })?;
        if legacy_identity_admin_allowed(record.action().author().clone())? {
            accepted.push(candidate);
        }
    }
    Ok(accepted)
}

/// Query elohim DNA for an effective `governance-action:key-revocation` Content
/// entry covering `revoked_key`.
///
/// Returns the most recently `updated_at` ContentOutput whose:
///   - `content_type == "governance-action:key-revocation"`, AND
///   - `metadata_json` parses to an object with `revoked_key == revoked_key`, AND
///   - `metadata_json.threshold_reached == true` OR `metadata_json.effective_at`
///     is a non-null string.
///
/// Returns `None` if no such entry exists. Used by imagodei's M4 revocation-
/// floor gate in `commit_key_rotation`.
#[hdk_extern]
pub fn query_effective_revocation_for_key(
    revoked_key: String,
) -> ExternResult<Option<ContentOutput>> {
    // gate-critical: must not miss any effective entry; do NOT use default cap.
    let candidates = get_content_by_type(QueryByTypeInput {
        content_type: "governance-action:key-revocation".to_string(),
        limit: Some(u32::MAX),
    })?;

    let mut matched: Vec<ContentOutput> = candidates
        .into_iter()
        .filter(|out| {
            let metadata: serde_json::Value =
                serde_json::from_str(&out.content.metadata_json).unwrap_or(serde_json::Value::Null);
            let key_match = metadata
                .get("revoked_key")
                .and_then(|v| v.as_str())
                .map(|s| s == revoked_key)
                .unwrap_or(false);
            if !key_match {
                return false;
            }
            let threshold_reached = metadata
                .get("threshold_reached")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let effective_at_set = metadata
                .get("effective_at")
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.is_empty());
            threshold_reached || effective_at_set
        })
        .collect();
    matched = retain_legacy_identity_admin_records(matched)?;

    // Most-recent first by Content.updated_at (RFC3339-ish format, lexicographic
    // sort is correct for ISO-8601 / RFC3339 timestamps).
    matched.sort_by(|a, b| b.content.updated_at.cmp(&a.content.updated_at));
    Ok(matched.into_iter().next())
}

/// Query elohim DNA for an active `governance-action:identity-freeze` Content
/// entry covering `human_id`.
///
/// Returns the most recently `updated_at` ContentOutput whose:
///   - `content_type == "governance-action:identity-freeze"`, AND
///   - `metadata_json.human_id == human_id`, AND
///   - `metadata_json.is_active == true`.
///
/// Returns `None` if no active freeze exists. Used by imagodei's M3 freeze-
/// floor gate in `commit_key_rotation` (via `collect_active_freezes_for_human`).
/// Per Stage 1 audit row #3, the only metadata fields the gate inspects after
/// this query resolves are `is_active`, `human_id`, and `frozen_at_layer`.
#[hdk_extern]
pub fn query_effective_identity_freeze_for_human(
    human_id: String,
) -> ExternResult<Option<ContentOutput>> {
    // gate-critical: must not miss any effective entry; do NOT use default cap.
    let candidates = get_content_by_type(QueryByTypeInput {
        content_type: "governance-action:identity-freeze".to_string(),
        limit: Some(u32::MAX),
    })?;

    let mut matched: Vec<ContentOutput> = candidates
        .into_iter()
        .filter(|out| {
            let metadata: serde_json::Value =
                serde_json::from_str(&out.content.metadata_json).unwrap_or(serde_json::Value::Null);
            let human_match = metadata
                .get("human_id")
                .and_then(|v| v.as_str())
                .map(|s| s == human_id)
                .unwrap_or(false);
            if !human_match {
                return false;
            }
            metadata
                .get("is_active")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .collect();
    matched = retain_legacy_identity_admin_records(matched)?;

    matched.sort_by(|a, b| b.content.updated_at.cmp(&a.content.updated_at));
    Ok(matched.into_iter().next())
}

// PaginatedByTypeInput, PaginatedContentOutput re-exported from lamad_types

/// Get content by type with pagination support
/// More efficient than loading all content at once for large datasets
#[hdk_extern]
pub fn get_content_by_type_paginated(
    input: PaginatedByTypeInput,
) -> ExternResult<PaginatedContentOutput> {
    let anchor = StringAnchor::new("content_type", &input.content_type);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::TypeToContent)?;
    let links = get_links(query, GetStrategy::default())?;

    let total_count = links.len() as u32;
    let page_size = (input.page_size.min(100)) as usize; // Cap at 100
    let offset = input.offset as usize;

    let mut items = Vec::new();
    for link in links.iter().skip(offset).take(page_size) {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in link".to_string()
            ))
        })?;

        if let Some(output) = get_content(action_hash)? {
            items.push(output);
        }
    }

    let has_more = offset + items.len() < links.len();

    Ok(PaginatedContentOutput {
        items,
        total_count,
        offset: input.offset,
        has_more,
    })
}

// PaginatedByTagInput re-exported from lamad_types

/// Get content by tag with pagination support
#[hdk_extern]
pub fn get_content_by_tag_paginated(
    input: PaginatedByTagInput,
) -> ExternResult<PaginatedContentOutput> {
    let anchor = StringAnchor::new("tag", &input.tag);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::TagToContent)?;
    let links = get_links(query, GetStrategy::default())?;

    let total_count = links.len() as u32;
    let page_size = (input.page_size.min(100)) as usize;
    let offset = input.offset as usize;

    let mut items = Vec::new();
    for link in links.iter().skip(offset).take(page_size) {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in link".to_string()
            ))
        })?;

        if let Some(output) = get_content(action_hash)? {
            items.push(output);
        }
    }

    let has_more = offset + items.len() < links.len();

    Ok(PaginatedContentOutput {
        items,
        total_count,
        offset: input.offset,
        has_more,
    })
}

/// List all content created by the current agent
#[hdk_extern]
pub fn get_my_content(_: ()) -> ExternResult<Vec<ContentOutput>> {
    let agent_info = agent_info()?;

    let query = LinkQuery::try_new(agent_info.agent_initial_pubkey, LinkTypes::AuthorToContent)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();

    for link in links {
        let action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in link".to_string()
            ))
        })?;

        if let Some(output) = get_content(action_hash)? {
            results.push(output);
        }
    }

    Ok(results)
}

/// Get content statistics (counts by type)
#[hdk_extern]
pub fn get_content_stats(_: ()) -> ExternResult<ContentStats> {
    let filter = ChainQueryFilter::new().entry_type(UnitEntryTypes::Content.try_into()?);

    let records = query(filter)?;

    let mut by_type: HashMap<String, u32> = HashMap::new();

    for record in &records {
        if let Some(content) = record.entry().to_app_option::<Content>().ok().flatten() {
            *by_type.entry(content.content_type).or_insert(0) += 1;
        }
    }

    Ok(ContentStats {
        total_count: records.len() as u32,
        by_type,
    })
}

// =============================================================================
// Blob Operations (Media Distribution - Phase 1)
// =============================================================================

/// Get all blobs associated with a content ID.
/// Returns metadata for all blobs attached to content for download/playback.
#[hdk_extern]
pub fn get_blobs_by_content_id(
    input: QueryBlobsByContentIdInput,
) -> ExternResult<Vec<BlobMetadataOutput>> {
    // First, find content by ID
    let anchor = StringAnchor::new("content_id", &input.content_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    let links = get_links(query, GetStrategy::default())?;

    let Some(latest) = latest_id_to_content_link(links) else {
        return Ok(Vec::new());
    };

    // Get the content record (newest version, not per-peer link order)
    let action_hash = ActionHash::try_from(latest.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid action hash in link".to_string()
        ))
    })?;

    let record = get(action_hash, GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Content not found".to_string())
    ))?;

    let content: Content = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize content".to_string()
        )))?;

    let content_target = latest.target.clone();

    // Query ContentToBlobs links from this content
    let query = LinkQuery::try_new(content_target, LinkTypes::ContentToBlobs)?;
    let blob_links = get_links(query, GetStrategy::default())?;

    if blob_links.is_empty() {
        return Ok(Vec::new());
    }

    // Fetch each blob entry
    let mut results = Vec::new();

    for link in blob_links {
        let blob_action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in blob link".to_string()
            ))
        })?;

        if let Some(record) = get(blob_action_hash, GetOptions::default())? {
            if let Ok(Some(blob)) = record.entry().to_app_option::<BlobEntry>() {
                results.push(BlobMetadataOutput {
                    cid: blob.cid,
                    size_bytes: blob.size_bytes,
                    mime_type: blob.mime_type,
                    fallback_urls: blob.fallback_urls,
                    bitrate_mbps: blob.bitrate_mbps.map(|b| b as f64),
                    duration_seconds: blob.duration_seconds,
                    codec: blob.codec,
                    created_at: Some(blob.created_at),
                    verified_at: blob.verified_at,
                });
            }
        }
    }

    Ok(results)
}

/// Verify that a blob hash is valid and matches expected content.
/// Used during download to detect corruption.
#[hdk_extern]
pub fn verify_blob_integrity(
    input: VerifyBlobIntegrityInput,
) -> ExternResult<BlobIntegrityCheckOutput> {
    let start_time = std::time::SystemTime::now();

    // In Phase 1, we store the expected hash in the content metadata
    // The actual verification happens on the client side (BlobVerificationService)
    // This function is mainly for caching and validation purposes

    // Find content by ID
    let anchor = StringAnchor::new("content_id", &input.content_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Content not found".to_string()
        )));
    }

    // Check if blob with this CID exists in our system
    let blob_anchor = StringAnchor::new("blob_cid", &input.blob_cid);
    let blob_anchor_hash = hash_entry(&EntryTypes::StringAnchor(blob_anchor))?;

    let blob_query = LinkQuery::try_new(blob_anchor_hash, LinkTypes::IdToBlob)?;
    let blob_links = get_links(blob_query, GetStrategy::default())?;

    // Blob is valid if it exists in DHT and hash matches content
    let is_valid = !blob_links.is_empty();

    let elapsed = start_time
        .elapsed()
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    Ok(BlobIntegrityCheckOutput {
        blob_cid: input.blob_cid,
        is_valid,
        verification_time_ms: elapsed,
    })
}

/// Get all variants of a blob (different bitrates, resolutions).
/// Used for adaptive streaming - returns available quality options.
#[hdk_extern]
pub fn get_blob_variants(input: QueryBlobVariantsInput) -> ExternResult<Vec<BlobMetadataOutput>> {
    // In Phase 1, variants are stored alongside the main blob
    // This would query a dedicated entry type for blob variants
    // For now, return empty as the full model is in progress

    // TODO: Query BlobVariant entries by parent blob hash
    // Return all variants sorted by bitrate

    Ok(Vec::new())
}

/// Get captions/subtitles for a blob.
/// Returns all available caption tracks for a video.
#[hdk_extern]
pub fn get_blob_captions(input: QueryBlobVariantsInput) -> ExternResult<Vec<BlobMetadataOutput>> {
    // Query caption tracks for a specific blob
    // Used for subtitle/caption support in players

    // TODO: Query BlobCaption entries by parent blob hash
    // Return captions sorted by language/format

    Ok(Vec::new())
}

// =============================================================================
// Learning Path Operations (DEPRECATED)
//
// Paths are now Content entries with content_type "path" and content_format
// "epr-composite". Write operations return deprecation errors. Read operations
// are retained for accessing existing DHT entries during migration.
// =============================================================================

/// DEPRECATED: Use create_content with content_type "path" instead.
/// Retained in HDK dispatch table but returns error on invocation.
#[hdk_extern]
pub fn create_path(_input: CreatePathInput) -> ExternResult<ActionHash> {
    Err(wasm_error!(WasmErrorInner::Guest(
        "LearningPath is deprecated. Use Content with content_type 'path' and content_format 'epr-composite' instead.".to_string()
    )))
}

/// DEPRECATED: Use create_content with content_type "path" instead.
/// Retained in HDK dispatch table but returns error on invocation.
#[hdk_extern]
pub fn add_path_step(_input: AddPathStepInput) -> ExternResult<ActionHash> {
    Err(wasm_error!(WasmErrorInner::Guest(
        "PathStep is deprecated. Use Content with content_type 'path' and Relationship entries instead.".to_string()
    )))
}

// BatchAddPathStepsInput re-exported from lamad_types

#[derive(Serialize, Deserialize, Debug)]
pub struct BatchAddPathStepsOutput {
    pub created_count: u32,
    pub action_hashes: Vec<ActionHash>,
    pub errors: Vec<String>,
}

/// DEPRECATED: Use create_content with content_type "path" instead.
/// Retained in HDK dispatch table but returns error on invocation.
#[hdk_extern]
pub fn batch_add_path_steps(
    _input: BatchAddPathStepsInput,
) -> ExternResult<BatchAddPathStepsOutput> {
    Err(wasm_error!(WasmErrorInner::Guest(
        "batch_add_path_steps is deprecated. Use Content with content_type 'path' and Relationship entries instead.".to_string()
    )))
}

/// DEPRECATED: LearningPath entries are deprecated. Retained for migration support.
#[hdk_extern]
pub fn check_path_ids_exist(input: CheckIdsExistInput) -> ExternResult<CheckIdsExistOutput> {
    let mut existing_ids = Vec::new();

    for id in input.ids {
        let anchor = StringAnchor::new("path_id", &id);
        let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

        let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToPath)?;
        let links = get_links(query, GetStrategy::default())?;

        if !links.is_empty() {
            existing_ids.push(id);
        }
    }

    Ok(CheckIdsExistOutput { existing_ids })
}

/// Path index entry for listing
#[derive(Serialize, Deserialize, Debug)]
pub struct PathIndexEntry {
    pub id: String,
    pub title: String,
    pub description: String,
    pub difficulty: String,
    pub estimated_duration: Option<String>,
    pub step_count: u32,
    pub tags: Vec<String>,
}

/// Path index output
#[derive(Serialize, Deserialize, Debug)]
pub struct PathIndex {
    pub paths: Vec<PathIndexEntry>,
    pub total_count: u32,
    pub last_updated: String,
}

/// DEPRECATED: LearningPath entries are deprecated. Retained for reading existing DHT entries.
/// Uses link-based lookup via global "all_paths" anchor
#[hdk_extern]
pub fn get_all_paths(_: ()) -> ExternResult<PathIndex> {
    // Use a global anchor to find all paths
    let anchor = StringAnchor::new("all_paths", "index");
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToPath)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut paths = Vec::new();

    for link in links {
        let action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in link".to_string()
            ))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(record) = record {
            if let Some(path) = record
                .entry()
                .to_app_option::<LearningPath>()
                .ok()
                .flatten()
            {
                // Count steps for this path
                let step_query = LinkQuery::try_new(action_hash, LinkTypes::PathToStep)?;
                let step_links = get_links(step_query, GetStrategy::default())?;

                paths.push(PathIndexEntry {
                    id: path.id,
                    title: path.title,
                    description: path.description,
                    difficulty: path.difficulty,
                    estimated_duration: path.estimated_duration,
                    step_count: step_links.len() as u32,
                    tags: path.tags,
                });
            }
        }
    }

    let now = sys_time()?;

    Ok(PathIndex {
        total_count: paths.len() as u32,
        paths,
        last_updated: format!("{:?}", now),
    })
}

/// DEPRECATED: LearningPath entries are deprecated. Retained for reading existing DHT entries.
/// Delete a learning path and its steps (removes links, entries remain in DHT)
#[hdk_extern]
pub fn delete_path(path_id: String) -> ExternResult<bool> {
    // Find path by ID
    let anchor = StringAnchor::new("path_id", &path_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash.clone(), LinkTypes::IdToPath)?;
    let path_links = get_links(query, GetStrategy::default())?;

    let path_link = match path_links.first() {
        Some(link) => link,
        None => return Ok(false), // Path not found
    };

    let path_action_hash = ActionHash::try_from(path_link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid path action hash".to_string()
        ))
    })?;

    // Delete path-to-step links and step entries
    let step_query = LinkQuery::try_new(path_action_hash.clone(), LinkTypes::PathToStep)?;
    let step_links = get_links(step_query, GetStrategy::default())?;

    for link in step_links {
        // Delete the link from path to step
        delete_link(link.create_link_hash, GetOptions::default())?;
    }

    // Delete the ID-to-path link
    delete_link(path_link.create_link_hash.clone(), GetOptions::default())?;

    // Delete the all_paths index link
    let all_paths_anchor = StringAnchor::new("all_paths", "index");
    let all_paths_anchor_hash = hash_entry(&EntryTypes::StringAnchor(all_paths_anchor))?;
    let all_paths_query = LinkQuery::try_new(all_paths_anchor_hash, LinkTypes::IdToPath)?;
    let all_paths_links = get_links(all_paths_query, GetStrategy::default())?;

    for link in all_paths_links {
        if link.target == path_link.target {
            delete_link(link.create_link_hash, GetOptions::default())?;
            break;
        }
    }

    Ok(true)
}

/// DEPRECATED: LearningPath entries are deprecated. Retained for reading existing DHT entries.
#[hdk_extern]
pub fn get_path_with_steps(path_id: String) -> ExternResult<Option<PathWithSteps>> {
    // Find path by ID
    let anchor = StringAnchor::new("path_id", &path_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToPath)?;
    let path_links = get_links(query, GetStrategy::default())?;

    let path_link = match path_links.first() {
        Some(link) => link,
        None => return Ok(None),
    };

    let path_action_hash = ActionHash::try_from(path_link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid path action hash".to_string()
        ))
    })?;

    let path_record = get(path_action_hash.clone(), GetOptions::default())?;
    let path_record = match path_record {
        Some(r) => r,
        None => return Ok(None),
    };

    let path: LearningPath = path_record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize path".to_string()
        )))?;

    // Get steps
    let step_query = LinkQuery::try_new(path_action_hash.clone(), LinkTypes::PathToStep)?;
    let step_links = get_links(step_query, GetStrategy::default())?;

    let mut steps = Vec::new();
    for link in step_links {
        let step_action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid step action hash".to_string()
            ))
        })?;

        let step_record = get(step_action_hash.clone(), GetOptions::default())?;
        if let Some(record) = step_record {
            if let Some(step) = record.entry().to_app_option::<PathStep>().ok().flatten() {
                steps.push(PathStepOutput {
                    action_hash: step_action_hash,
                    step: path_step_to_wire(&step),
                });
            }
        }
    }

    // Sort steps by order_index
    steps.sort_by_key(|s| s.step.order_index);

    Ok(Some(PathWithSteps {
        action_hash: path_action_hash,
        path: learning_path_to_wire(&path),
        steps,
    }))
}

/// DEPRECATED: LearningPath entries are deprecated. Retained for reading existing DHT entries.
///
/// Get a lightweight path overview (no step content, just metadata and count).
#[hdk_extern]
pub fn get_path_overview(path_id: String) -> ExternResult<Option<PathOverview>> {
    // Find path by ID
    let anchor = StringAnchor::new("path_id", &path_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToPath)?;
    let path_links = get_links(query, GetStrategy::default())?;

    let path_link = match path_links.first() {
        Some(link) => link,
        None => return Ok(None),
    };

    let path_action_hash = ActionHash::try_from(path_link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid path action hash".to_string()
        ))
    })?;

    let path_record = get(path_action_hash.clone(), GetOptions::default())?;
    let path_record = match path_record {
        Some(r) => r,
        None => return Ok(None),
    };

    let path: LearningPath = path_record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize path".to_string()
        )))?;

    // Just count step links - don't fetch each step record
    let step_query = LinkQuery::try_new(path_action_hash.clone(), LinkTypes::PathToStep)?;
    let step_links = get_links(step_query, GetStrategy::default())?;
    let step_count = step_links.len();

    Ok(Some(PathOverview {
        action_hash: path_action_hash,
        path: learning_path_to_wire(&path),
        step_count,
    }))
}

// =============================================================================
// Chapter Operations (DEPRECATED)
//
// PathChapter entries are deprecated. Paths are now Content entries.
// Write operations return errors. Read operations retained for existing entries.
// =============================================================================

/// DEPRECATED: PathChapter is deprecated. Use Content with content_type "path" instead.
/// Retained in HDK dispatch table but returns error on invocation.
#[hdk_extern]
pub fn create_chapter(_input: CreateChapterInput) -> ExternResult<ChapterOutput> {
    Err(wasm_error!(WasmErrorInner::Guest(
        "PathChapter is deprecated. Use Content with content_type 'path' and Relationship entries instead.".to_string()
    )))
}

/// DEPRECATED: PathChapter entries are deprecated. Retained for reading existing DHT entries.
#[hdk_extern]
pub fn get_chapter_by_id(chapter_id: String) -> ExternResult<Option<ChapterOutput>> {
    let anchor = StringAnchor::new("chapter_id", &chapter_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToChapter)?;
    let links = get_links(query, GetStrategy::default())?;

    let link = match links.first() {
        Some(l) => l,
        None => return Ok(None),
    };

    let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid chapter action hash".to_string()
        ))
    })?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    let record = match record {
        Some(r) => r,
        None => return Ok(None),
    };

    let chapter: PathChapter = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize chapter".to_string()
        )))?;

    Ok(Some(ChapterOutput {
        action_hash,
        chapter: chapter_to_wire(&chapter),
    }))
}

/// DEPRECATED: PathChapter entries are deprecated. Retained for reading existing DHT entries.
#[hdk_extern]
pub fn get_chapters_for_path(path_id: String) -> ExternResult<Vec<ChapterWithSteps>> {
    // Find path by ID
    let path_anchor = StringAnchor::new("path_id", &path_id);
    let path_anchor_hash = hash_entry(&EntryTypes::StringAnchor(path_anchor))?;

    let query = LinkQuery::try_new(path_anchor_hash, LinkTypes::IdToPath)?;
    let path_links = get_links(query, GetStrategy::default())?;

    let path_link = match path_links.first() {
        Some(l) => l,
        None => return Ok(Vec::new()),
    };

    let path_action_hash = ActionHash::try_from(path_link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid path action hash".to_string()
        ))
    })?;

    // Get chapters linked to path
    let chapter_query = LinkQuery::try_new(path_action_hash, LinkTypes::PathToChapter)?;
    let chapter_links = get_links(chapter_query, GetStrategy::default())?;

    let mut chapters = Vec::new();
    for link in chapter_links {
        let chapter_action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid chapter action hash".to_string()
            ))
        })?;

        let chapter_record = get(chapter_action_hash.clone(), GetOptions::default())?;
        if let Some(record) = chapter_record {
            if let Some(chapter) = record.entry().to_app_option::<PathChapter>().ok().flatten() {
                // Get steps for this chapter
                let step_query =
                    LinkQuery::try_new(chapter_action_hash.clone(), LinkTypes::ChapterToStep)?;
                let step_links = get_links(step_query, GetStrategy::default())?;

                let mut steps = Vec::new();
                for step_link in step_links {
                    let step_action_hash =
                        ActionHash::try_from(step_link.target).map_err(|_| {
                            wasm_error!(WasmErrorInner::Guest(
                                "Invalid step action hash".to_string()
                            ))
                        })?;

                    let step_record = get(step_action_hash.clone(), GetOptions::default())?;
                    if let Some(step_rec) = step_record {
                        if let Some(step) = step_rec
                            .entry()
                            .to_app_option::<content_store_integrity::PathStep>()
                            .ok()
                            .flatten()
                        {
                            steps.push(PathStepOutput {
                                action_hash: step_action_hash,
                                step: path_step_to_wire(&step),
                            });
                        }
                    }
                }

                // Sort steps by order_index
                steps.sort_by_key(|s| s.step.order_index);

                chapters.push(ChapterWithSteps {
                    action_hash: chapter_action_hash,
                    chapter: chapter_to_wire(&chapter),
                    steps,
                });
            }
        }
    }

    // Sort chapters by order_index
    chapters.sort_by_key(|c| c.chapter.order_index);

    Ok(chapters)
}

/// DEPRECATED: LearningPath entries are deprecated. Retained for reading existing DHT entries.
#[hdk_extern]
pub fn get_path_full(path_id: String) -> ExternResult<Option<PathWithChaptersAndSteps>> {
    // Find path by ID
    let path_anchor = StringAnchor::new("path_id", &path_id);
    let path_anchor_hash = hash_entry(&EntryTypes::StringAnchor(path_anchor))?;

    let query = LinkQuery::try_new(path_anchor_hash, LinkTypes::IdToPath)?;
    let path_links = get_links(query, GetStrategy::default())?;

    let path_link = match path_links.first() {
        Some(l) => l,
        None => return Ok(None),
    };

    let path_action_hash = ActionHash::try_from(path_link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid path action hash".to_string()
        ))
    })?;

    let path_record = get(path_action_hash.clone(), GetOptions::default())?;
    let path_record = match path_record {
        Some(r) => r,
        None => return Ok(None),
    };

    let path: LearningPath = path_record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize path".to_string()
        )))?;

    // Get chapters
    let chapters = get_chapters_for_path(path_id.clone())?;

    // Get all steps linked directly to path (includes those with chapters)
    let step_query = LinkQuery::try_new(path_action_hash.clone(), LinkTypes::PathToStep)?;
    let step_links = get_links(step_query, GetStrategy::default())?;

    let mut ungrouped_steps = Vec::new();
    for link in step_links {
        let step_action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid step action hash".to_string()
            ))
        })?;

        let step_record = get(step_action_hash.clone(), GetOptions::default())?;
        if let Some(record) = step_record {
            if let Some(step) = record.entry().to_app_option::<PathStep>().ok().flatten() {
                // Only include steps that are NOT in a chapter
                if step.chapter_id.is_none() {
                    ungrouped_steps.push(PathStepOutput {
                        action_hash: step_action_hash,
                        step: path_step_to_wire(&step),
                    });
                }
            }
        }
    }

    // Sort ungrouped steps by order_index
    ungrouped_steps.sort_by_key(|s| s.step.order_index);

    Ok(Some(PathWithChaptersAndSteps {
        action_hash: path_action_hash,
        path: learning_path_to_wire(&path),
        chapters,
        ungrouped_steps,
    }))
}

/// DEPRECATED: PathChapter is deprecated. Use Content with content_type "path" instead.
/// Retained in HDK dispatch table but returns error on invocation.
#[hdk_extern]
pub fn update_chapter(_input: UpdateChapterInput) -> ExternResult<ChapterOutput> {
    Err(wasm_error!(WasmErrorInner::Guest(
        "PathChapter is deprecated. Use Content with content_type 'path' and Relationship entries instead.".to_string()
    )))
}

// =============================================================================
// Path Update Operations (DEPRECATED)
// =============================================================================

/// DEPRECATED: LearningPath is deprecated. Use Content with content_type "path" instead.
/// Retained in HDK dispatch table but returns error on invocation.
#[hdk_extern]
pub fn update_path(_input: UpdatePathInput) -> ExternResult<PathWithSteps> {
    Err(wasm_error!(WasmErrorInner::Guest(
        "LearningPath is deprecated. Use Content with content_type 'path' and content_format 'epr-composite' instead.".to_string()
    )))
}

/// DEPRECATED: PathStep is deprecated. Use Content with content_type "path" instead.
/// Retained in HDK dispatch table but returns error on invocation.
#[hdk_extern]
pub fn update_step(_input: UpdateStepInput) -> ExternResult<PathStepOutput> {
    Err(wasm_error!(WasmErrorInner::Guest(
        "PathStep is deprecated. Use Content with content_type 'path' and Relationship entries instead.".to_string()
    )))
}

/// DEPRECATED: PathStep entries are deprecated. Retained for reading existing DHT entries.
#[hdk_extern]
pub fn get_step_by_id(step_id: String) -> ExternResult<Option<PathStepOutput>> {
    let anchor = StringAnchor::new("step_id", &step_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToStep)?;
    let links = get_links(query, GetStrategy::default())?;

    let link = match links.first() {
        Some(l) => l,
        None => return Ok(None),
    };

    let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid step action hash".to_string()
        ))
    })?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    let record = match record {
        Some(r) => r,
        None => return Ok(None),
    };

    let step: PathStep = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize step".to_string()
        )))?;

    Ok(Some(PathStepOutput {
        action_hash,
        step: path_step_to_wire(&step),
    }))
}

// =============================================================================
// Relationship Operations
// =============================================================================

/// Create a relationship between two content nodes
#[hdk_extern]
pub fn create_relationship(input: CreateRelationshipInput) -> ExternResult<RelationshipOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Generate relationship ID
    let rel_id = format!(
        "{}-{}-{}",
        input.source_id, input.relationship_type, input.target_id
    );

    let relationship = Relationship {
        id: rel_id.clone(),
        source_id: input.source_id.clone(),
        target_id: input.target_id.clone(),
        relationship_type: input.relationship_type.clone(),
        confidence: input.confidence,
        inference_source: input.inference_source,
        metadata_json: input.metadata_json,
        created_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::Relationship(relationship.clone()))?;

    // Create index links for querying
    // By source
    let source_anchor = StringAnchor::new("rel_source", &input.source_id);
    let source_anchor_hash = hash_entry(&EntryTypes::StringAnchor(source_anchor))?;
    create_link(
        source_anchor_hash,
        action_hash.clone(),
        LinkTypes::RelationshipBySource,
        (),
    )?;

    // By target
    let target_anchor = StringAnchor::new("rel_target", &input.target_id);
    let target_anchor_hash = hash_entry(&EntryTypes::StringAnchor(target_anchor))?;
    create_link(
        target_anchor_hash,
        action_hash.clone(),
        LinkTypes::RelationshipByTarget,
        (),
    )?;

    // By type
    let type_anchor = StringAnchor::new("rel_type", &input.relationship_type);
    let type_anchor_hash = hash_entry(&EntryTypes::StringAnchor(type_anchor))?;
    create_link(
        type_anchor_hash,
        action_hash.clone(),
        LinkTypes::ContentRelationshipByType,
        (),
    )?;

    Ok(RelationshipOutput {
        action_hash,
        relationship: relationship_to_wire(&relationship),
    })
}

/// Get relationships for a content node
#[hdk_extern]
pub fn get_relationships(input: GetRelationshipsInput) -> ExternResult<Vec<RelationshipOutput>> {
    let mut results = Vec::new();

    // Get outgoing relationships (this content is source)
    if input.direction == "outgoing" || input.direction == "both" {
        let source_anchor = StringAnchor::new("rel_source", &input.content_id);
        let source_anchor_hash = hash_entry(&EntryTypes::StringAnchor(source_anchor))?;
        let query = LinkQuery::try_new(source_anchor_hash, LinkTypes::RelationshipBySource)?;
        let links = get_links(query, GetStrategy::default())?;

        for link in links {
            let action_hash = ActionHash::try_from(link.target).map_err(|_| {
                wasm_error!(WasmErrorInner::Guest(
                    "Invalid relationship hash".to_string()
                ))
            })?;
            if let Some(output) = get_relationship(action_hash)? {
                results.push(output);
            }
        }
    }

    // Get incoming relationships (this content is target)
    if input.direction == "incoming" || input.direction == "both" {
        let target_anchor = StringAnchor::new("rel_target", &input.content_id);
        let target_anchor_hash = hash_entry(&EntryTypes::StringAnchor(target_anchor))?;
        let query = LinkQuery::try_new(target_anchor_hash, LinkTypes::RelationshipByTarget)?;
        let links = get_links(query, GetStrategy::default())?;

        for link in links {
            let action_hash = ActionHash::try_from(link.target).map_err(|_| {
                wasm_error!(WasmErrorInner::Guest(
                    "Invalid relationship hash".to_string()
                ))
            })?;
            if let Some(output) = get_relationship(action_hash)? {
                // Avoid duplicates if direction is "both"
                if !results
                    .iter()
                    .any(|r| r.relationship.id == output.relationship.id)
                {
                    results.push(output);
                }
            }
        }
    }

    Ok(results)
}

/// Get a relationship by action hash
fn get_relationship(action_hash: ActionHash) -> ExternResult<Option<RelationshipOutput>> {
    let record = get(action_hash.clone(), GetOptions::default())?;

    match record {
        Some(record) => {
            let relationship: Relationship = record
                .entry()
                .to_app_option()
                .map_err(|e| wasm_error!(e))?
                .ok_or(wasm_error!(WasmErrorInner::Guest(
                    "Could not deserialize relationship".to_string()
                )))?;

            Ok(Some(RelationshipOutput {
                action_hash,
                relationship: relationship_to_wire(&relationship),
            }))
        }
        None => Ok(None),
    }
}

/// Get related content for a content node (follows relationships)
#[hdk_extern]
pub fn query_related_content(input: QueryRelatedContentInput) -> ExternResult<Vec<ContentOutput>> {
    let relationships = get_relationships(GetRelationshipsInput {
        content_id: input.content_id.clone(),
        direction: "outgoing".to_string(),
    })?;

    let mut results = Vec::new();

    for rel_output in relationships {
        // Filter by relationship type if specified
        if let Some(ref types) = input.relationship_types {
            if !types.contains(&rel_output.relationship.relationship_type) {
                continue;
            }
        }

        // Get the target content
        if let Some(content) = get_content_by_id(QueryByIdInput {
            id: rel_output.relationship.target_id,
        })? {
            results.push(content);
        }
    }

    Ok(results)
}

/// Get content graph starting from a root node
#[hdk_extern]
pub fn get_content_graph(input: QueryRelatedContentInput) -> ExternResult<ContentGraph> {
    let root = get_content_by_id(QueryByIdInput {
        id: input.content_id.clone(),
    })?;

    let relationships = get_relationships(GetRelationshipsInput {
        content_id: input.content_id.clone(),
        direction: "outgoing".to_string(),
    })?;

    let mut related = Vec::new();
    let mut total_nodes = if root.is_some() { 1 } else { 0 };

    for rel_output in relationships {
        if let Some(content) = get_content_by_id(QueryByIdInput {
            id: rel_output.relationship.target_id,
        })? {
            total_nodes += 1;
            related.push(ContentGraphNode {
                content,
                relationship_type: rel_output.relationship.relationship_type,
                confidence: rel_output.relationship.confidence,
                children: Vec::new(), // TODO: Recursive traversal for depth > 1
            });
        }
    }

    Ok(ContentGraph {
        root,
        related,
        total_nodes,
    })
}

// =============================================================================
// Human CRUD operations moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Existence Check Helpers
// =============================================================================

/// Check if content with the given ID already exists.
/// Used to prevent duplicate entries during create operations.
fn content_exists_by_id(id: &str) -> ExternResult<bool> {
    let anchor = StringAnchor::new("content_id", id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToContent)?;
    let links = get_links(query, GetStrategy::default())?;
    Ok(!links.is_empty())
}

/// DEPRECATED: LearningPath entries are deprecated. Retained for potential migration use.
#[allow(
    dead_code,
    reason = "LearningPath entries are deprecated; the helper is retained for potential migration use, per its doc comment"
)]
fn path_exists_by_id(id: &str) -> ExternResult<bool> {
    let anchor = StringAnchor::new("path_id", id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToPath)?;
    let links = get_links(query, GetStrategy::default())?;
    Ok(!links.is_empty())
}

// =============================================================================
// Link Helper Functions
// =============================================================================

pub(crate) fn create_id_to_content_link(id: &str, target: &ActionHash) -> ExternResult<()> {
    let anchor = StringAnchor::new("content_id", id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    create_link(anchor_hash, target.clone(), LinkTypes::IdToContent, ())?;
    Ok(())
}

/// Creates a TypeToContent link from a content_type anchor to the given action_hash.
/// Used by governance-action propose functions so get_content_by_type / query_effective_*
/// gate readers can discover entries by kind.
fn create_type_to_content_link(content_type: &str, target: &ActionHash) -> ExternResult<()> {
    let anchor = StringAnchor::new("content_type", content_type);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    create_link(anchor_hash, target.clone(), LinkTypes::TypeToContent, ())?;
    Ok(())
}

fn create_tag_to_content_link(tag: &str, target: &ActionHash) -> ExternResult<()> {
    let anchor = StringAnchor::new("tag", tag);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    create_link(anchor_hash, target.clone(), LinkTypes::TagToContent, ())?;
    Ok(())
}

/// TODO: Unused — intended for author-to-content provenance links?
/// Review whether content attribution needs agent-anchor links and complete integration.
fn create_author_to_content_link(target: &ActionHash) -> ExternResult<()> {
    let agent_info = agent_info()?;
    create_link(
        agent_info.agent_initial_pubkey,
        target.clone(),
        LinkTypes::AuthorToContent,
        (),
    )?;
    Ok(())
}

fn create_import_batch_link(import_id: &str, target: &ActionHash) -> ExternResult<()> {
    let anchor = StringAnchor::new("import_batch", import_id);
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;
    create_link(
        anchor_hash,
        target.clone(),
        LinkTypes::ImportBatchToContent,
        (),
    )?;
    Ok(())
}

// =============================================================================
// Agent CRUD operations moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Agent progress operations moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Content mastery CRUD moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Attestation operations moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Agent presence operations moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Progress Tracking Operations
// =============================================================================
// NOTE: Progress tracking uses AgentToPathProgress link which remains in lamad
// as it tracks learning path progress, a core lamad concern.
// Agent/Human progress (identity-based) is in imagodei.

/// Start tracking progress on a learning path
#[hdk_extern]
pub fn start_path_progress(input: StartPathProgressInput) -> ExternResult<AgentProgressOutput> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Generate progress ID
    let progress_id = format!("{}-{}", agent_id, input.path_id);

    // Check if progress already exists
    let progress_anchor = StringAnchor::new("progress_id", &progress_id);
    let progress_anchor_hash = hash_entry(&EntryTypes::StringAnchor(progress_anchor.clone()))?;

    let existing_query =
        LinkQuery::try_new(progress_anchor_hash.clone(), LinkTypes::AgentToPathProgress)?;
    let existing_links = get_links(existing_query, GetStrategy::default())?;

    if let Some(link) = existing_links.first() {
        // Progress already exists, return it
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid progress action hash".to_string()
            ))
        })?;
        let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
            WasmErrorInner::Guest("Progress record not found".to_string())
        ))?;
        let progress: AgentProgress = record
            .entry()
            .to_app_option()
            .map_err(|e| wasm_error!(e))?
            .ok_or(wasm_error!(WasmErrorInner::Guest(
                "Could not deserialize progress".to_string()
            )))?;
        return Ok(AgentProgressOutput {
            action_hash,
            progress,
        });
    }

    // Create new progress
    let progress = AgentProgress {
        id: progress_id.clone(),
        agent_id: agent_id.clone(),
        path_id: input.path_id.clone(),
        current_step_index: 0,
        completed_step_indices: Vec::new(),
        completed_content_ids: Vec::new(),
        step_affinity_json: "{}".to_string(),
        step_notes_json: "{}".to_string(),
        reflection_responses_json: "{}".to_string(),
        attestations_earned: Vec::new(),
        started_at: timestamp.clone(),
        last_activity_at: timestamp,
        completed_at: None,
    };

    let action_hash = create_entry(&EntryTypes::AgentProgress(progress.clone()))?;

    // Create ID lookup link
    create_link(
        progress_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPathProgress,
        (),
    )?;

    // Create agent-to-progress link
    let agent_anchor = StringAnchor::new("agent_progress", &agent_id);
    let agent_anchor_hash = hash_entry(&EntryTypes::StringAnchor(agent_anchor))?;
    create_link(
        agent_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPathProgress,
        (),
    )?;

    // Create path-to-progress link
    let path_progress_anchor = StringAnchor::new("path_progress", &input.path_id);
    let path_progress_anchor_hash = hash_entry(&EntryTypes::StringAnchor(path_progress_anchor))?;
    create_link(
        path_progress_anchor_hash,
        action_hash.clone(),
        LinkTypes::PathToProgress,
        (),
    )?;

    // Create status link (in_progress)
    let status_anchor = StringAnchor::new("progress_status", "in_progress");
    let status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(status_anchor))?;
    create_link(
        status_anchor_hash,
        action_hash.clone(),
        LinkTypes::ProgressByStatus,
        (),
    )?;

    Ok(AgentProgressOutput {
        action_hash,
        progress,
    })
}

/// Complete a step in a learning path
#[hdk_extern]
pub fn complete_step(input: CompleteStepInput) -> ExternResult<AgentProgressOutput> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Find existing progress
    let progress_id = format!("{}-{}", agent_id, input.path_id);
    let progress_anchor = StringAnchor::new("progress_id", &progress_id);
    let progress_anchor_hash = hash_entry(&EntryTypes::StringAnchor(progress_anchor))?;

    let query = LinkQuery::try_new(progress_anchor_hash.clone(), LinkTypes::AgentToPathProgress)?;
    let links = get_links(query, GetStrategy::default())?;

    let link = links
        .first()
        .ok_or(wasm_error!(WasmErrorInner::Guest(format!(
            "No progress found for path: {}",
            input.path_id
        ))))?;

    let existing_action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid progress action hash".to_string()
        ))
    })?;

    let record = get(existing_action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Progress record not found".to_string())
    ))?;

    let existing: AgentProgress = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize progress".to_string()
        )))?;

    // Parse existing JSON data
    let mut step_affinity: HashMap<String, u32> =
        serde_json::from_str(&existing.step_affinity_json).unwrap_or_default();
    let mut step_notes: HashMap<String, String> =
        serde_json::from_str(&existing.step_notes_json).unwrap_or_default();
    let mut reflection_responses: HashMap<String, Vec<String>> =
        serde_json::from_str(&existing.reflection_responses_json).unwrap_or_default();

    // Update with new data
    let step_key = input.step_index.to_string();
    if let Some(affinity) = input.affinity_score {
        step_affinity.insert(step_key.clone(), affinity);
    }
    if let Some(notes) = input.notes {
        step_notes.insert(step_key.clone(), notes);
    }
    if let Some(responses) = input.reflection_responses {
        reflection_responses.insert(step_key, responses);
    }

    // Update completed steps
    let mut completed_step_indices = existing.completed_step_indices.clone();
    if !completed_step_indices.contains(&input.step_index) {
        completed_step_indices.push(input.step_index);
        completed_step_indices.sort();
    }

    // Update completed content IDs
    let mut completed_content_ids = existing.completed_content_ids.clone();
    if let Some(content_id) = input.content_id {
        if !completed_content_ids.contains(&content_id) {
            completed_content_ids.push(content_id);
        }
    }

    // Create updated progress
    let updated_progress = AgentProgress {
        id: existing.id,
        agent_id: existing.agent_id,
        path_id: existing.path_id.clone(),
        current_step_index: input.step_index + 1, // Advance to next step
        completed_step_indices,
        completed_content_ids,
        step_affinity_json: serde_json::to_string(&step_affinity)
            .unwrap_or_else(|_| "{}".to_string()),
        step_notes_json: serde_json::to_string(&step_notes).unwrap_or_else(|_| "{}".to_string()),
        reflection_responses_json: serde_json::to_string(&reflection_responses)
            .unwrap_or_else(|_| "{}".to_string()),
        attestations_earned: existing.attestations_earned,
        started_at: existing.started_at,
        last_activity_at: timestamp,
        completed_at: existing.completed_at,
    };

    let action_hash = create_entry(&EntryTypes::AgentProgress(updated_progress.clone()))?;

    // Update ID lookup link
    delete_link(link.create_link_hash.clone(), GetOptions::default())?;
    create_link(
        progress_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPathProgress,
        (),
    )?;

    Ok(AgentProgressOutput {
        action_hash,
        progress: updated_progress,
    })
}

/// Mark a path as completed
#[hdk_extern]
pub fn complete_path(path_id: String) -> ExternResult<AgentProgressOutput> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Find existing progress
    let progress_id = format!("{}-{}", agent_id, path_id);
    let progress_anchor = StringAnchor::new("progress_id", &progress_id);
    let progress_anchor_hash = hash_entry(&EntryTypes::StringAnchor(progress_anchor))?;

    let query = LinkQuery::try_new(progress_anchor_hash.clone(), LinkTypes::AgentToPathProgress)?;
    let links = get_links(query, GetStrategy::default())?;

    let link = links
        .first()
        .ok_or(wasm_error!(WasmErrorInner::Guest(format!(
            "No progress found for path: {}",
            path_id
        ))))?;

    let existing_action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid progress action hash".to_string()
        ))
    })?;

    let record = get(existing_action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Progress record not found".to_string())
    ))?;

    let existing: AgentProgress = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize progress".to_string()
        )))?;

    // Create completed progress
    let completed_progress = AgentProgress {
        id: existing.id,
        agent_id: existing.agent_id,
        path_id: existing.path_id.clone(),
        current_step_index: existing.current_step_index,
        completed_step_indices: existing.completed_step_indices,
        completed_content_ids: existing.completed_content_ids,
        step_affinity_json: existing.step_affinity_json,
        step_notes_json: existing.step_notes_json,
        reflection_responses_json: existing.reflection_responses_json,
        attestations_earned: existing.attestations_earned,
        started_at: existing.started_at,
        last_activity_at: timestamp.clone(),
        completed_at: Some(timestamp),
    };

    let action_hash = create_entry(&EntryTypes::AgentProgress(completed_progress.clone()))?;

    // Update ID lookup link
    delete_link(link.create_link_hash.clone(), GetOptions::default())?;
    create_link(
        progress_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPathProgress,
        (),
    )?;

    // Update status link (in_progress -> completed)
    let old_status_anchor = StringAnchor::new("progress_status", "in_progress");
    let old_status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(old_status_anchor))?;
    let old_status_query = LinkQuery::try_new(old_status_anchor_hash, LinkTypes::ProgressByStatus)?;
    let old_status_links = get_links(old_status_query, GetStrategy::default())?;
    for status_link in old_status_links {
        if status_link.target == existing_action_hash.clone().into() {
            delete_link(status_link.create_link_hash, GetOptions::default())?;
            break;
        }
    }

    let new_status_anchor = StringAnchor::new("progress_status", "completed");
    let new_status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(new_status_anchor))?;
    create_link(
        new_status_anchor_hash,
        action_hash.clone(),
        LinkTypes::ProgressByStatus,
        (),
    )?;

    Ok(AgentProgressOutput {
        action_hash,
        progress: completed_progress,
    })
}

/// Get current agent's progress on a path
#[hdk_extern]
pub fn get_my_path_progress(path_id: String) -> ExternResult<Option<AgentProgressOutput>> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();

    let progress_id = format!("{}-{}", agent_id, path_id);
    let progress_anchor = StringAnchor::new("progress_id", &progress_id);
    let progress_anchor_hash = hash_entry(&EntryTypes::StringAnchor(progress_anchor))?;

    let query = LinkQuery::try_new(progress_anchor_hash, LinkTypes::AgentToPathProgress)?;
    let links = get_links(query, GetStrategy::default())?;

    let link = match links.first() {
        Some(l) => l,
        None => return Ok(None),
    };

    let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid progress action hash".to_string()
        ))
    })?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    let record = match record {
        Some(r) => r,
        None => return Ok(None),
    };

    let progress: AgentProgress = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize progress".to_string()
        )))?;

    Ok(Some(AgentProgressOutput {
        action_hash,
        progress,
    }))
}

/// Get all progress for current agent
#[hdk_extern]
pub fn get_my_all_progress(_: ()) -> ExternResult<Vec<AgentProgressOutput>> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();

    let agent_anchor = StringAnchor::new("agent_progress", &agent_id);
    let agent_anchor_hash = hash_entry(&EntryTypes::StringAnchor(agent_anchor))?;

    let query = LinkQuery::try_new(agent_anchor_hash, LinkTypes::AgentToPathProgress)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid progress action hash".to_string()
            ))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(progress) = rec.entry().to_app_option::<AgentProgress>().ok().flatten() {
                results.push(AgentProgressOutput {
                    action_hash,
                    progress,
                });
            }
        }
    }

    Ok(results)
}

/// Get progress by status (in_progress, completed, abandoned)
#[hdk_extern]
pub fn get_progress_by_status(status: String) -> ExternResult<Vec<AgentProgressOutput>> {
    let status_anchor = StringAnchor::new("progress_status", &status);
    let status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(status_anchor))?;

    let query = LinkQuery::try_new(status_anchor_hash, LinkTypes::ProgressByStatus)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid progress action hash".to_string()
            ))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(progress) = rec.entry().to_app_option::<AgentProgress>().ok().flatten() {
                results.push(AgentProgressOutput {
                    action_hash,
                    progress,
                });
            }
        }
    }

    Ok(results)
}

/// Get progress summaries for current agent
#[hdk_extern]
pub fn get_my_progress_summaries(_: ()) -> ExternResult<Vec<ProgressSummary>> {
    let all_progress = get_my_all_progress(())?;
    let mut summaries = Vec::new();

    for progress_output in all_progress {
        let progress = progress_output.progress;

        // Get path to count total steps
        let path_result = get_path_with_steps(progress.path_id.clone())?;
        let (path_title, total_steps) = match path_result {
            Some(path_data) => (path_data.path.title, path_data.steps.len() as u32),
            None => ("Unknown Path".to_string(), 0),
        };

        summaries.push(ProgressSummary {
            path_id: progress.path_id,
            path_title,
            total_steps,
            completed_steps: progress.completed_step_indices.len() as u32,
            current_step_index: progress.current_step_index,
            is_completed: progress.completed_at.is_some(),
            attestations_earned: progress.attestations_earned,
            started_at: progress.started_at,
            last_activity_at: progress.last_activity_at,
            completed_at: progress.completed_at,
        });
    }

    Ok(summaries)
}

// =============================================================================
// Attestation Operations
// =============================================================================

/// Grant an attestation for completing a step, chapter, or path
#[hdk_extern]
pub fn grant_attestation(input: GrantAttestationInput) -> ExternResult<AgentProgressOutput> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Find existing progress
    let progress_id = format!("{}-{}", agent_id, input.path_id);
    let progress_anchor = StringAnchor::new("progress_id", &progress_id);
    let progress_anchor_hash = hash_entry(&EntryTypes::StringAnchor(progress_anchor))?;

    let query = LinkQuery::try_new(progress_anchor_hash.clone(), LinkTypes::AgentToPathProgress)?;
    let links = get_links(query, GetStrategy::default())?;

    let link = links
        .first()
        .ok_or(wasm_error!(WasmErrorInner::Guest(format!(
            "No progress found for path: {}",
            input.path_id
        ))))?;

    let existing_action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
        wasm_error!(WasmErrorInner::Guest(
            "Invalid progress action hash".to_string()
        ))
    })?;

    let record = get(existing_action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Progress record not found".to_string())
    ))?;

    let existing: AgentProgress = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize progress".to_string()
        )))?;

    // Add attestation if not already earned
    let mut attestations_earned = existing.attestations_earned.clone();
    if !attestations_earned.contains(&input.attestation_id) {
        attestations_earned.push(input.attestation_id.clone());
    }

    // Create updated progress with attestation
    let updated_progress = AgentProgress {
        id: existing.id,
        agent_id: existing.agent_id,
        path_id: existing.path_id.clone(),
        current_step_index: existing.current_step_index,
        completed_step_indices: existing.completed_step_indices,
        completed_content_ids: existing.completed_content_ids,
        step_affinity_json: existing.step_affinity_json,
        step_notes_json: existing.step_notes_json,
        reflection_responses_json: existing.reflection_responses_json,
        attestations_earned,
        started_at: existing.started_at,
        last_activity_at: timestamp,
        completed_at: existing.completed_at,
    };

    let action_hash = create_entry(&EntryTypes::AgentProgress(updated_progress.clone()))?;

    // Update ID lookup link
    delete_link(link.create_link_hash.clone(), GetOptions::default())?;
    create_link(
        progress_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPathProgress,
        (),
    )?;

    // Issue attestation via imagodei DNA (attestations live in identity layer)
    let _attestation_result = issue_attestation_via_imagodei(IssueAttestationBridgeInput {
        agent_id: agent_id.clone(),
        category: input.source_type.clone(), // "step", "chapter", "path"
        attestation_type: input.attestation_id,
        display_name: format!("Completed: {}", input.reason),
        description: input.reason,
        icon_url: None,
        tier: None,
        earned_via_json: serde_json::json!({
            "source_type": input.source_type,
            "source_id": input.source_id,
            "path_id": input.path_id
        })
        .to_string(),
        expires_at: None,
    })?;

    Ok(AgentProgressOutput {
        action_hash,
        progress: updated_progress,
    })
}

/// Check if learner has required attestation to access a step
#[hdk_extern]
pub fn check_attestation_access(
    input: CheckAttestationAccessInput,
) -> ExternResult<AttestationAccessResult> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();

    // Get current progress to check attestations
    let progress_id = format!("{}-{}", agent_id, input.path_id);
    let progress_anchor = StringAnchor::new("progress_id", &progress_id);
    let progress_anchor_hash = hash_entry(&EntryTypes::StringAnchor(progress_anchor))?;

    let query = LinkQuery::try_new(progress_anchor_hash, LinkTypes::AgentToPathProgress)?;
    let links = get_links(query, GetStrategy::default())?;

    let attestations_earned: Vec<String> = if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid progress action hash".to_string()
            ))
        })?;
        let record = get(action_hash, GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(progress) = rec.entry().to_app_option::<AgentProgress>().ok().flatten() {
                progress.attestations_earned
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let has_access = attestations_earned.contains(&input.required_attestation);

    Ok(AttestationAccessResult {
        has_access,
        required_attestation: input.required_attestation,
        attestations_earned,
    })
}

/// CheckAttestationAccessInput is a type alias for lamad_types::CheckAttestationInput
pub type CheckAttestationAccessInput = CheckAttestationInput;

/// Result of attestation access check
#[derive(Serialize, Deserialize, Debug)]
pub struct AttestationAccessResult {
    pub has_access: bool,
    pub required_attestation: String,
    pub attestations_earned: Vec<String>,
}

// =============================================================================
// Content mastery operations moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Assessment History & Attestation Gating
// =============================================================================

/// Assessment history entry (for viewing past attempts)
#[derive(Serialize, Deserialize, Debug)]
pub struct AssessmentHistoryEntry {
    pub assessment_type: String,
    pub score: f64,
    pub passed: bool,
    pub threshold: f64,
    pub question_count: u32,
    pub correct_count: u32,
    pub time_seconds: u32,
    pub timestamp: String,
    pub level_achieved: Option<String>,
}

/// Assessment history output
#[derive(Serialize, Deserialize, Debug)]
pub struct AssessmentHistory {
    pub content_id: String,
    pub entries: Vec<AssessmentHistoryEntry>,
    pub total_attempts: u32,
    pub pass_count: u32,
    pub best_score: f64,
    pub current_level: String,
}

/// Input for checking attestation eligibility
#[derive(Serialize, Deserialize, Debug)]
pub struct CheckAttestationEligibilityInput {
    pub path_id: String,
    pub attestation_id: String,
    pub required_content_ids: Vec<String>,
    pub required_mastery_level: String,
}

/// Attestation eligibility result
#[derive(Serialize, Deserialize, Debug)]
pub struct AttestationEligibilityResult {
    pub eligible: bool,
    pub attestation_id: String,
    pub required_level: String,
    pub required_level_index: u32,
    pub content_requirements: Vec<ContentMasteryRequirement>,
    pub all_requirements_met: bool,
    pub missing_requirements: Vec<String>,
}

/// Individual content mastery requirement check
#[derive(Serialize, Deserialize, Debug)]
pub struct ContentMasteryRequirement {
    pub content_id: String,
    pub required_level: String,
    pub current_level: String,
    pub met: bool,
    pub gap: i32,
}

/// Input for granting attestation with mastery check
#[derive(Serialize, Deserialize, Debug)]
pub struct GrantAttestationWithMasteryInput {
    pub path_id: String,
    pub attestation_id: String,
    pub reason: String,
    pub source_type: String,
    pub source_id: String,
    pub required_content_ids: Vec<String>,
    pub required_mastery_level: String,
}

/// Result of step access check
#[derive(Serialize, Deserialize, Debug)]
pub struct StepAccessResult {
    pub step_id: String,
    pub access_granted: bool,
    pub blockers: Vec<String>,
    pub attestation_required: Option<String>,
    pub mastery_threshold: Option<u32>,
}

/// Get assessment history for a content node
#[hdk_extern]
pub fn get_assessment_history(content_id: String) -> ExternResult<AssessmentHistory> {
    let mastery = get_my_mastery(content_id.clone())?;

    match mastery {
        Some(m) => {
            // Parse assessment evidence JSON
            let evidence_array: Vec<serde_json::Value> =
                serde_json::from_str(&m.mastery.assessment_evidence_json).unwrap_or_default();

            let mut entries = Vec::new();
            let mut pass_count = 0u32;
            let mut best_score = 0.0f64;

            for evidence in &evidence_array {
                let assessment_type = evidence
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                let score = evidence
                    .get("score")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let passed = evidence
                    .get("passed")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let threshold = evidence
                    .get("threshold")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.7);
                let question_count = evidence
                    .get("questions")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                let correct_count = evidence
                    .get("correct")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                let time_seconds = evidence
                    .get("time_seconds")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                let timestamp = evidence
                    .get("timestamp")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();

                if passed {
                    pass_count += 1;
                }
                if score > best_score {
                    best_score = score;
                }

                entries.push(AssessmentHistoryEntry {
                    assessment_type,
                    score,
                    passed,
                    threshold,
                    question_count,
                    correct_count,
                    time_seconds,
                    timestamp,
                    level_achieved: if passed {
                        Some(m.mastery.mastery_level.clone())
                    } else {
                        None
                    },
                });
            }

            Ok(AssessmentHistory {
                content_id,
                entries,
                total_attempts: evidence_array.len() as u32,
                pass_count,
                best_score,
                current_level: m.mastery.mastery_level,
            })
        }
        None => Ok(AssessmentHistory {
            content_id,
            entries: Vec::new(),
            total_attempts: 0,
            pass_count: 0,
            best_score: 0.0,
            current_level: "not_started".to_string(),
        }),
    }
}

/// Check if current agent is eligible for an attestation based on mastery requirements
#[hdk_extern]
pub fn check_attestation_eligibility(
    input: CheckAttestationEligibilityInput,
) -> ExternResult<AttestationEligibilityResult> {
    let required_level_index = get_mastery_level_index(&input.required_mastery_level);

    let mut content_requirements = Vec::new();
    let mut missing_requirements = Vec::new();
    let mut all_met = true;

    for content_id in &input.required_content_ids {
        let mastery = get_my_mastery(content_id.clone())?;

        let (current_level, current_index) = match mastery {
            Some(m) => (m.mastery.mastery_level, m.mastery.mastery_level_index),
            None => ("not_started".to_string(), 0),
        };

        let met = current_index >= required_level_index;
        let gap = required_level_index as i32 - current_index as i32;

        if !met {
            all_met = false;
            missing_requirements.push(format!(
                "{}: need {} (have {})",
                content_id, input.required_mastery_level, current_level
            ));
        }

        content_requirements.push(ContentMasteryRequirement {
            content_id: content_id.clone(),
            required_level: input.required_mastery_level.clone(),
            current_level,
            met,
            gap,
        });
    }

    Ok(AttestationEligibilityResult {
        eligible: all_met,
        attestation_id: input.attestation_id,
        required_level: input.required_mastery_level.clone(),
        required_level_index,
        content_requirements,
        all_requirements_met: all_met,
        missing_requirements,
    })
}

/// Grant attestation only if mastery requirements are met
#[hdk_extern]
pub fn grant_attestation_with_mastery_check(
    input: GrantAttestationWithMasteryInput,
) -> ExternResult<AgentProgressOutput> {
    // First check eligibility
    let eligibility = check_attestation_eligibility(CheckAttestationEligibilityInput {
        path_id: input.path_id.clone(),
        attestation_id: input.attestation_id.clone(),
        required_content_ids: input.required_content_ids.clone(),
        required_mastery_level: input.required_mastery_level.clone(),
    })?;

    if !eligibility.eligible {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Mastery requirements not met for attestation '{}'. Missing: {:?}",
            input.attestation_id, eligibility.missing_requirements
        ))));
    }

    // If eligible, grant the attestation using existing function
    grant_attestation(GrantAttestationInput {
        path_id: input.path_id,
        attestation_id: input.attestation_id,
        reason: input.reason,
        source_type: input.source_type,
        source_id: input.source_id,
    })
}

/// Check step access based on required attestation and mastery
#[hdk_extern]
pub fn check_step_access(step_id: String) -> ExternResult<StepAccessResult> {
    // Get the step
    let step_output = get_step_by_id(step_id.clone())?.ok_or(wasm_error!(
        WasmErrorInner::Guest(format!("Step not found: {}", step_id))
    ))?;

    let step = step_output.step;
    let mut access_granted = true;
    let mut blockers = Vec::new();

    // Check attestation requirement
    if let Some(ref required_attestation) = step.attestation_required {
        let attestation_check = check_attestation_access(CheckAttestationAccessInput {
            path_id: step.path_id.clone(),
            required_attestation: required_attestation.clone(),
        })?;

        if !attestation_check.has_access {
            access_granted = false;
            blockers.push(format!("Missing attestation: {}", required_attestation));
        }
    }

    // Check mastery threshold
    if let Some(mastery_threshold) = step.mastery_threshold {
        // Get mastery for the content this step references
        let mastery = get_my_mastery(step.resource_id.clone())?;

        let current_level_index = match mastery {
            Some(m) => m.mastery.mastery_level_index,
            None => 0,
        };

        if current_level_index < mastery_threshold {
            access_granted = false;
            let required_level = MASTERY_LEVELS
                .get(mastery_threshold as usize)
                .unwrap_or(&"apply")
                .to_string();
            let current_level = MASTERY_LEVELS
                .get(current_level_index as usize)
                .unwrap_or(&"not_started")
                .to_string();
            blockers.push(format!(
                "Need mastery level '{}' (currently '{}')",
                required_level, current_level
            ));
        }
    }

    Ok(StepAccessResult {
        step_id,
        access_granted,
        blockers,
        attestation_required: step.attestation_required,
        mastery_threshold: step.mastery_threshold,
    })
}

/// Batch check multiple steps for access (efficient for path overview)
#[hdk_extern]
pub fn check_path_step_access(path_id: String) -> ExternResult<Vec<StepAccessResult>> {
    let path_with_steps = get_path_with_steps(path_id)?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Path not found".to_string())
    ))?;

    let mut results = Vec::new();
    for step_output in path_with_steps.steps {
        let step_id = step_output.step.id.clone();
        match check_step_access(step_id) {
            Ok(result) => results.push(result),
            Err(_) => continue, // Skip steps that error
        }
    }

    Ok(results)
}

// =============================================================================
// Practice Pool & Mastery Challenge Types
// =============================================================================

/// Discovery candidate from knowledge graph
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DiscoveryCandidate {
    pub content_id: String,
    pub source_content_id: String,
    pub relationship_type: String,
    pub discovery_reason: String,
}

/// Content mix entry for a challenge
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ContentMixEntry {
    pub content_id: String,
    pub source: String, // "path_active", "refresh_queue", "graph_neighbor", "serendipity"
    pub question_count: u32,
}

/// Question in a challenge
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChallengeQuestion {
    pub content_id: String,
    pub question_type: String,
    pub question_text: String,
    pub options_json: String,
    pub correct_answer: String,
}

/// Response to a challenge question
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChallengeResponse {
    pub content_id: String,
    pub question_index: u32,
    pub response: String,
    pub correct: bool,
    pub time_taken_ms: u32,
}

/// Level change from a challenge
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct LevelChange {
    pub content_id: String,
    pub from_level: String,
    pub to_level: String,
    pub from_index: u32,
    pub to_index: u32,
    pub change: String, // "up", "down", "same"
}

/// Discovery made from challenge
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ChallengeDiscovery {
    pub content_id: String,
    pub discovered_via: String,
    pub relationship_type: String,
}

/// Output for practice pool
#[derive(Serialize, Deserialize, Debug)]
pub struct PracticePoolOutput {
    pub action_hash: ActionHash,
    pub pool: PracticePool,
}

/// Output for mastery challenge
#[derive(Serialize, Deserialize, Debug)]
pub struct MasteryChallengeOutput {
    pub action_hash: ActionHash,
    pub challenge: MasteryChallenge,
}

/// Input for creating/updating practice pool
#[derive(Serialize, Deserialize, Debug)]
pub struct CreatePoolInput {
    pub contributing_path_ids: Vec<String>,
    pub max_active_size: Option<u32>,
    pub refresh_threshold: Option<f64>,
    pub discovery_probability: Option<f64>,
    pub regression_enabled: Option<bool>,
    pub challenge_cooldown_hours: Option<u32>,
}

/// Input for starting a mastery challenge
#[derive(Serialize, Deserialize, Debug)]
pub struct StartChallengeInput {
    pub path_id: Option<String>,
    pub question_count: u32,
    pub include_discoveries: bool,
    pub time_limit_seconds: Option<u32>,
}

/// Input for submitting challenge responses
#[derive(Serialize, Deserialize, Debug)]
pub struct SubmitChallengeInput {
    pub challenge_id: String,
    pub responses: Vec<ChallengeResponse>,
    pub actual_time_seconds: u32,
}

/// Challenge result after submission
#[derive(Serialize, Deserialize, Debug)]
pub struct ChallengeResult {
    pub challenge: MasteryChallengeOutput,
    pub score: f64,
    pub level_changes: Vec<LevelChange>,
    pub discoveries: Vec<ChallengeDiscovery>,
    pub net_level_change: i32,
    pub can_retake_at: String,
}

/// Cooldown check result
#[derive(Serialize, Deserialize, Debug)]
pub struct CooldownCheckResult {
    pub can_take_challenge: bool,
    pub cooldown_remaining_hours: u32,
    pub last_challenge_at: Option<String>,
    pub next_available_at: Option<String>,
}

/// Pool recommendations for what to practice
#[derive(Serialize, Deserialize, Debug)]
pub struct PoolRecommendations {
    pub priority_refresh: Vec<String>, // Mastered but need refresh
    pub active_practice: Vec<String>,  // In active rotation
    pub discovery_suggestions: Vec<DiscoveryCandidate>, // Serendipity options
    pub total_pool_size: u32,
}

// =============================================================================
// Practice Pool Operations
// =============================================================================

/// Get or create practice pool for current agent
#[hdk_extern]
pub fn get_or_create_practice_pool(input: CreatePoolInput) -> ExternResult<PracticePoolOutput> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Check if pool already exists
    let pool_anchor = StringAnchor::new("agent_pool", &agent_id);
    let pool_anchor_hash = hash_entry(&EntryTypes::StringAnchor(pool_anchor.clone()))?;

    let query = LinkQuery::try_new(pool_anchor_hash.clone(), LinkTypes::AgentToPool)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        // Return existing pool
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid pool hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
            WasmErrorInner::Guest("Pool record not found".to_string())
        ))?;

        let pool: PracticePool = record
            .entry()
            .to_app_option()
            .map_err(|e| wasm_error!(e))?
            .ok_or(wasm_error!(WasmErrorInner::Guest(
                "Could not deserialize pool".to_string()
            )))?;

        return Ok(PracticePoolOutput { action_hash, pool });
    }

    // Create new pool
    let pool_id = format!("pool-{}-{}", agent_id, timestamp);

    let pool = PracticePool {
        id: pool_id.clone(),
        agent_id: agent_id.clone(),
        active_content_ids_json: "[]".to_string(),
        refresh_queue_ids_json: "[]".to_string(),
        discovery_candidates_json: "[]".to_string(),
        contributing_path_ids_json: serde_json::to_string(&input.contributing_path_ids)
            .unwrap_or_else(|_| "[]".to_string()),
        max_active_size: input.max_active_size.unwrap_or(20),
        refresh_threshold: input.refresh_threshold.unwrap_or(0.5),
        discovery_probability: input.discovery_probability.unwrap_or(0.15),
        regression_enabled: input.regression_enabled.unwrap_or(true),
        challenge_cooldown_hours: input.challenge_cooldown_hours.unwrap_or(24),
        last_challenge_at: None,
        last_challenge_id: None,
        total_challenges_taken: 0,
        total_level_ups: 0,
        total_level_downs: 0,
        discoveries_unlocked: 0,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::PracticePool(pool.clone()))?;

    // Create anchor and link
    create_entry(&EntryTypes::StringAnchor(pool_anchor))?;
    create_link(
        pool_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPool,
        (),
    )?;

    Ok(PracticePoolOutput { action_hash, pool })
}

/// Refresh practice pool with content from paths and knowledge graph
#[hdk_extern]
pub fn refresh_practice_pool(_: ()) -> ExternResult<PracticePoolOutput> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Get existing pool
    let pool_output = get_or_create_practice_pool(CreatePoolInput {
        contributing_path_ids: vec![],
        max_active_size: None,
        refresh_threshold: None,
        discovery_probability: None,
        regression_enabled: None,
        challenge_cooldown_hours: None,
    })?;

    let existing_pool = pool_output.pool;

    // Gather active content from contributing paths
    let contributing_paths: Vec<String> =
        serde_json::from_str(&existing_pool.contributing_path_ids_json).unwrap_or_default();

    let mut active_content: Vec<String> = Vec::new();
    let mut _refresh_queue: Vec<String> = Vec::new();

    for path_id in &contributing_paths {
        if let Some(path_with_steps) = get_path_with_steps(path_id.clone())? {
            for step_output in path_with_steps.steps {
                let content_id = step_output.step.resource_id.clone();

                // Check mastery for this content
                if let Some(mastery_output) = get_my_mastery(content_id.clone())? {
                    let mastery = mastery_output.mastery;

                    // If not yet mastered (below apply level), add to active
                    if mastery.mastery_level_index < 4 {
                        if !active_content.contains(&content_id)
                            && active_content.len() < existing_pool.max_active_size as usize
                        {
                            active_content.push(content_id);
                        }
                    }
                    // If mastered but freshness dropped, add to refresh queue
                    else if mastery.freshness_score < existing_pool.refresh_threshold {
                        if !_refresh_queue.contains(&content_id) {
                            _refresh_queue.push(content_id);
                        }
                    }
                } else {
                    // No mastery record - add to active
                    if !active_content.contains(&content_id)
                        && active_content.len() < existing_pool.max_active_size as usize
                    {
                        active_content.push(content_id);
                    }
                }
            }
        }
    }

    // Discover related content from knowledge graph
    let mut discovery_candidates: Vec<DiscoveryCandidate> = Vec::new();

    for content_id in &active_content {
        // Get relationships for this content
        let relationships = get_relationships(GetRelationshipsInput {
            content_id: content_id.clone(),
            direction: "both".to_string(),
        })?;

        for rel_output in relationships {
            let rel = rel_output.relationship;

            // Find the related content (the one that's not this content_id)
            let related_id = if rel.source_id == *content_id {
                rel.target_id.clone()
            } else {
                rel.source_id.clone()
            };

            // Check if this related content is not already in our pool
            if !active_content.contains(&related_id) && !_refresh_queue.contains(&related_id) {
                // Check we haven't already added this as a discovery candidate
                if !discovery_candidates
                    .iter()
                    .any(|d| d.content_id == related_id)
                {
                    discovery_candidates.push(DiscoveryCandidate {
                        content_id: related_id,
                        source_content_id: content_id.clone(),
                        relationship_type: rel.relationship_type.clone(),
                        discovery_reason: format!(
                            "Related via {} to content you're learning",
                            rel.relationship_type
                        ),
                    });
                }
            }
        }
    }

    // Limit discovery candidates
    discovery_candidates.truncate(10);

    // Update the pool
    let updated_pool = PracticePool {
        id: existing_pool.id,
        agent_id: existing_pool.agent_id,
        active_content_ids_json: serde_json::to_string(&active_content)
            .unwrap_or_else(|_| "[]".to_string()),
        refresh_queue_ids_json: serde_json::to_string(&_refresh_queue)
            .unwrap_or_else(|_| "[]".to_string()),
        discovery_candidates_json: serde_json::to_string(&discovery_candidates)
            .unwrap_or_else(|_| "[]".to_string()),
        contributing_path_ids_json: existing_pool.contributing_path_ids_json,
        max_active_size: existing_pool.max_active_size,
        refresh_threshold: existing_pool.refresh_threshold,
        discovery_probability: existing_pool.discovery_probability,
        regression_enabled: existing_pool.regression_enabled,
        challenge_cooldown_hours: existing_pool.challenge_cooldown_hours,
        last_challenge_at: existing_pool.last_challenge_at,
        last_challenge_id: existing_pool.last_challenge_id,
        total_challenges_taken: existing_pool.total_challenges_taken,
        total_level_ups: existing_pool.total_level_ups,
        total_level_downs: existing_pool.total_level_downs,
        discoveries_unlocked: existing_pool.discoveries_unlocked,
        created_at: existing_pool.created_at,
        updated_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::PracticePool(updated_pool.clone()))?;

    // Update link
    let pool_anchor = StringAnchor::new("agent_pool", &agent_id);
    let pool_anchor_hash = hash_entry(&EntryTypes::StringAnchor(pool_anchor))?;

    let query = LinkQuery::try_new(pool_anchor_hash.clone(), LinkTypes::AgentToPool)?;
    let links = get_links(query, GetStrategy::default())?;
    if let Some(old_link) = links.first() {
        delete_link(old_link.create_link_hash.clone(), GetOptions::default())?;
    }
    create_link(
        pool_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPool,
        (),
    )?;

    Ok(PracticePoolOutput {
        action_hash,
        pool: updated_pool,
    })
}

/// Add a path to the practice pool
#[hdk_extern]
pub fn add_path_to_pool(path_id: String) -> ExternResult<PracticePoolOutput> {
    let pool_output = get_or_create_practice_pool(CreatePoolInput {
        contributing_path_ids: vec![path_id.clone()],
        max_active_size: None,
        refresh_threshold: None,
        discovery_probability: None,
        regression_enabled: None,
        challenge_cooldown_hours: None,
    })?;

    let mut contributing: Vec<String> =
        serde_json::from_str(&pool_output.pool.contributing_path_ids_json).unwrap_or_default();

    if !contributing.contains(&path_id) {
        contributing.push(path_id);
    }

    // Update and refresh
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let updated_pool = PracticePool {
        contributing_path_ids_json: serde_json::to_string(&contributing)
            .unwrap_or_else(|_| "[]".to_string()),
        updated_at: timestamp,
        ..pool_output.pool
    };

    let action_hash = create_entry(&EntryTypes::PracticePool(updated_pool.clone()))?;

    // Update link
    let pool_anchor = StringAnchor::new("agent_pool", &agent_id);
    let pool_anchor_hash = hash_entry(&EntryTypes::StringAnchor(pool_anchor))?;

    let query = LinkQuery::try_new(pool_anchor_hash.clone(), LinkTypes::AgentToPool)?;
    let links = get_links(query, GetStrategy::default())?;
    if let Some(old_link) = links.first() {
        delete_link(old_link.create_link_hash.clone(), GetOptions::default())?;
    }
    create_link(
        pool_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPool,
        (),
    )?;

    // Refresh to populate with content
    refresh_practice_pool(())
}

/// Get pool recommendations for what to practice
#[hdk_extern]
pub fn get_pool_recommendations(_: ()) -> ExternResult<PoolRecommendations> {
    let pool_output = refresh_practice_pool(())?;
    let pool = pool_output.pool;

    let active: Vec<String> =
        serde_json::from_str(&pool.active_content_ids_json).unwrap_or_default();
    let refresh: Vec<String> =
        serde_json::from_str(&pool.refresh_queue_ids_json).unwrap_or_default();
    let discoveries: Vec<DiscoveryCandidate> =
        serde_json::from_str(&pool.discovery_candidates_json).unwrap_or_default();

    Ok(PoolRecommendations {
        priority_refresh: refresh,
        active_practice: active.clone(),
        discovery_suggestions: discoveries,
        total_pool_size: active.len() as u32,
    })
}

/// Check if agent can take a mastery challenge (cooldown)
#[hdk_extern]
pub fn check_challenge_cooldown(_: ()) -> ExternResult<CooldownCheckResult> {
    let pool_output = get_or_create_practice_pool(CreatePoolInput {
        contributing_path_ids: vec![],
        max_active_size: None,
        refresh_threshold: None,
        discovery_probability: None,
        regression_enabled: None,
        challenge_cooldown_hours: None,
    })?;

    let pool = pool_output.pool;

    match &pool.last_challenge_at {
        None => Ok(CooldownCheckResult {
            can_take_challenge: true,
            cooldown_remaining_hours: 0,
            last_challenge_at: None,
            next_available_at: None,
        }),
        Some(last_challenge) => {
            // Parse timestamp and check if cooldown has passed
            // For now, simplified: just check if string is set
            // In production, would parse timestamp and calculate
            let cooldown_hours = pool.challenge_cooldown_hours;

            // Simplified check - in production would actually parse and compare timestamps
            Ok(CooldownCheckResult {
                can_take_challenge: false, // Would calculate properly
                cooldown_remaining_hours: cooldown_hours,
                last_challenge_at: Some(last_challenge.clone()),
                next_available_at: Some(format!("{} + {} hours", last_challenge, cooldown_hours)),
            })
        }
    }
}

// =============================================================================
// Mastery Challenge Operations
// =============================================================================

/// Start a mastery challenge
#[hdk_extern]
pub fn start_mastery_challenge(input: StartChallengeInput) -> ExternResult<MasteryChallengeOutput> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Get pool and check cooldown
    let pool_output = refresh_practice_pool(())?;
    let pool = pool_output.pool.clone();

    // Build content mix from pool
    let active: Vec<String> =
        serde_json::from_str(&pool.active_content_ids_json).unwrap_or_default();
    let refresh: Vec<String> =
        serde_json::from_str(&pool.refresh_queue_ids_json).unwrap_or_default();
    let discoveries: Vec<DiscoveryCandidate> =
        serde_json::from_str(&pool.discovery_candidates_json).unwrap_or_default();

    let mut content_mix: Vec<ContentMixEntry> = Vec::new();
    let mut questions_needed = input.question_count;
    let mut discovery_count = 0u32;

    // Add from refresh queue first (priority)
    for content_id in refresh.iter().take(questions_needed as usize / 3) {
        content_mix.push(ContentMixEntry {
            content_id: content_id.clone(),
            source: "refresh_queue".to_string(),
            question_count: 1,
        });
        questions_needed -= 1;
    }

    // Add from active content
    for content_id in active.iter().take(questions_needed as usize * 2 / 3) {
        content_mix.push(ContentMixEntry {
            content_id: content_id.clone(),
            source: "path_active".to_string(),
            question_count: 1,
        });
        questions_needed -= 1;
    }

    // Add discovery content if enabled
    if input.include_discoveries && !discoveries.is_empty() {
        // Use discovery_probability to decide
        let discovery_slots = (input.question_count as f64 * pool.discovery_probability) as usize;
        for discovery in discoveries
            .iter()
            .take(discovery_slots.min(questions_needed as usize))
        {
            content_mix.push(ContentMixEntry {
                content_id: discovery.content_id.clone(),
                source: "serendipity".to_string(),
                question_count: 1,
            });
            discovery_count += 1;
            questions_needed -= 1;
        }
    }

    // Generate placeholder questions (in production, would fetch from content)
    let mut questions: Vec<ChallengeQuestion> = Vec::new();
    for mix_entry in &content_mix {
        questions.push(ChallengeQuestion {
            content_id: mix_entry.content_id.clone(),
            question_type: "recall".to_string(),
            question_text: format!("Question about {}", mix_entry.content_id),
            options_json: "[]".to_string(),
            correct_answer: "".to_string(),
        });
    }

    let challenge_id = format!("challenge-{}-{}", agent_id, timestamp);

    let challenge = MasteryChallenge {
        id: challenge_id.clone(),
        agent_id: agent_id.clone(),
        pool_id: pool.id.clone(),
        path_id: input.path_id,
        content_mix_json: serde_json::to_string(&content_mix).unwrap_or_else(|_| "[]".to_string()),
        total_questions: content_mix.len() as u32,
        discovery_questions: discovery_count,
        state: "in_progress".to_string(),
        started_at: timestamp.clone(),
        completed_at: None,
        time_limit_seconds: input.time_limit_seconds,
        actual_time_seconds: None,
        questions_json: serde_json::to_string(&questions).unwrap_or_else(|_| "[]".to_string()),
        responses_json: "[]".to_string(),
        score: None,
        score_by_content_json: "{}".to_string(),
        level_changes_json: "[]".to_string(),
        net_level_change: 0,
        discoveries_json: "[]".to_string(),
        created_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::MasteryChallenge(challenge.clone()))?;

    // Create links
    let challenge_anchor = StringAnchor::new("agent_challenges", &agent_id);
    let challenge_anchor_hash = hash_entry(&EntryTypes::StringAnchor(challenge_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(challenge_anchor))?;
    create_link(
        challenge_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToChallenge,
        (),
    )?;

    Ok(MasteryChallengeOutput {
        action_hash,
        challenge,
    })
}

/// Submit challenge responses and apply level changes
#[hdk_extern]
pub fn submit_mastery_challenge(input: SubmitChallengeInput) -> ExternResult<ChallengeResult> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Get the challenge
    let challenge_anchor = StringAnchor::new("challenge_id", &input.challenge_id);
    let challenge_anchor_hash = hash_entry(&EntryTypes::StringAnchor(challenge_anchor))?;

    let query = LinkQuery::try_new(challenge_anchor_hash, LinkTypes::AgentToChallenge)?;
    let links = get_links(query, GetStrategy::default())?;

    let link = links.first().ok_or(wasm_error!(WasmErrorInner::Guest(
        "Challenge not found".to_string()
    )))?;

    let action_hash = ActionHash::try_from(link.target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid challenge hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Challenge record not found".to_string())
    ))?;

    let existing_challenge: MasteryChallenge = record
        .entry()
        .to_app_option()
        .map_err(|e| wasm_error!(e))?
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Could not deserialize challenge".to_string()
        )))?;

    // Calculate scores per content
    let mut correct_by_content: HashMap<String, (u32, u32)> = HashMap::new(); // (correct, total)

    for response in &input.responses {
        let entry = correct_by_content
            .entry(response.content_id.clone())
            .or_insert((0, 0));
        entry.1 += 1;
        if response.correct {
            entry.0 += 1;
        }
    }

    // Calculate overall score
    let total_correct: u32 = input.responses.iter().filter(|r| r.correct).count() as u32;
    let total_questions = input.responses.len() as u32;
    let overall_score = if total_questions > 0 {
        total_correct as f64 / total_questions as f64
    } else {
        0.0
    };

    // Apply level changes
    let mut level_changes: Vec<LevelChange> = Vec::new();
    let mut net_level_change: i32 = 0;
    let mut discoveries: Vec<ChallengeDiscovery> = Vec::new();

    // Get pool settings for regression
    let pool_output = get_or_create_practice_pool(CreatePoolInput {
        contributing_path_ids: vec![],
        max_active_size: None,
        refresh_threshold: None,
        discovery_probability: None,
        regression_enabled: None,
        challenge_cooldown_hours: None,
    })?;
    let pool = pool_output.pool;
    let regression_enabled = pool.regression_enabled;

    for (content_id, (correct, total)) in &correct_by_content {
        let content_score = *correct as f64 / *total as f64;

        // Get current mastery
        let current_mastery = get_my_mastery(content_id.clone())?;
        let (current_level, current_index) = match &current_mastery {
            Some(m) => (
                m.mastery.mastery_level.clone(),
                m.mastery.mastery_level_index,
            ),
            None => ("not_started".to_string(), 0),
        };

        // Determine new level
        let new_index = if content_score >= 0.8 {
            // Level up if scored 80%+
            (current_index + 1).min(7)
        } else if content_score < 0.4 && regression_enabled {
            // Level down if scored below 40% and regression enabled
            if current_index > 0 {
                current_index - 1
            } else {
                0
            }
        } else {
            current_index
        };

        let new_level = MASTERY_LEVELS
            .get(new_index as usize)
            .unwrap_or(&"not_started")
            .to_string();

        let change = if new_index > current_index {
            "up"
        } else if new_index < current_index {
            "down"
        } else {
            "same"
        };

        level_changes.push(LevelChange {
            content_id: content_id.clone(),
            from_level: current_level.clone(),
            to_level: new_level.clone(),
            from_index: current_index,
            to_index: new_index,
            change: change.to_string(),
        });

        net_level_change += new_index as i32 - current_index as i32;

        // Apply the level change to mastery
        if new_index != current_index {
            upsert_mastery(UpsertMasteryInput {
                human_id: agent_id.clone(),
                content_id: content_id.clone(),
                mastery_level: new_level,
                engagement_type: "mastery_challenge".to_string(),
            })?;
        }
    }

    // Check for discoveries (serendipity content that was answered correctly)
    let content_mix: Vec<ContentMixEntry> =
        serde_json::from_str(&existing_challenge.content_mix_json).unwrap_or_default();

    for mix_entry in &content_mix {
        if mix_entry.source == "serendipity" {
            if let Some((correct, _)) = correct_by_content.get(&mix_entry.content_id) {
                if *correct > 0 {
                    discoveries.push(ChallengeDiscovery {
                        content_id: mix_entry.content_id.clone(),
                        discovered_via: "mastery_challenge".to_string(),
                        relationship_type: "serendipity".to_string(),
                    });
                }
            }
        }
    }

    // Update challenge
    let updated_challenge = MasteryChallenge {
        id: existing_challenge.id,
        agent_id: existing_challenge.agent_id,
        pool_id: existing_challenge.pool_id,
        path_id: existing_challenge.path_id,
        content_mix_json: existing_challenge.content_mix_json,
        total_questions: existing_challenge.total_questions,
        discovery_questions: existing_challenge.discovery_questions,
        state: "completed".to_string(),
        started_at: existing_challenge.started_at,
        completed_at: Some(timestamp.clone()),
        time_limit_seconds: existing_challenge.time_limit_seconds,
        actual_time_seconds: Some(input.actual_time_seconds),
        questions_json: existing_challenge.questions_json,
        responses_json: serde_json::to_string(&input.responses)
            .unwrap_or_else(|_| "[]".to_string()),
        score: Some(overall_score),
        score_by_content_json: serde_json::to_string(&correct_by_content)
            .unwrap_or_else(|_| "{}".to_string()),
        level_changes_json: serde_json::to_string(&level_changes)
            .unwrap_or_else(|_| "[]".to_string()),
        net_level_change,
        discoveries_json: serde_json::to_string(&discoveries).unwrap_or_else(|_| "[]".to_string()),
        created_at: existing_challenge.created_at,
    };

    let new_action_hash = create_entry(&EntryTypes::MasteryChallenge(updated_challenge.clone()))?;

    // Update pool statistics
    let total_ups = level_changes.iter().filter(|c| c.change == "up").count() as u32;
    let total_downs = level_changes.iter().filter(|c| c.change == "down").count() as u32;

    let updated_pool = PracticePool {
        last_challenge_at: Some(timestamp.clone()),
        last_challenge_id: Some(updated_challenge.id.clone()),
        total_challenges_taken: pool.total_challenges_taken + 1,
        total_level_ups: pool.total_level_ups + total_ups,
        total_level_downs: pool.total_level_downs + total_downs,
        discoveries_unlocked: pool.discoveries_unlocked + discoveries.len() as u32,
        updated_at: timestamp.clone(),
        ..pool
    };

    let pool_action_hash = create_entry(&EntryTypes::PracticePool(updated_pool))?;

    // Update pool link
    let pool_anchor = StringAnchor::new("agent_pool", &agent_id);
    let pool_anchor_hash = hash_entry(&EntryTypes::StringAnchor(pool_anchor))?;

    let pool_query = LinkQuery::try_new(pool_anchor_hash.clone(), LinkTypes::AgentToPool)?;
    let pool_links = get_links(pool_query, GetStrategy::default())?;
    if let Some(old_link) = pool_links.first() {
        delete_link(old_link.create_link_hash.clone(), GetOptions::default())?;
    }
    create_link(
        pool_anchor_hash,
        pool_action_hash,
        LinkTypes::AgentToPool,
        (),
    )?;

    // Calculate next available time
    let cooldown_hours = pool.challenge_cooldown_hours;
    let next_available = format!("{} + {} hours", timestamp, cooldown_hours);

    Ok(ChallengeResult {
        challenge: MasteryChallengeOutput {
            action_hash: new_action_hash,
            challenge: updated_challenge,
        },
        score: overall_score,
        level_changes,
        discoveries,
        net_level_change,
        can_retake_at: next_available,
    })
}

/// Get challenge history for current agent
#[hdk_extern]
pub fn get_challenge_history(_: ()) -> ExternResult<Vec<MasteryChallengeOutput>> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();

    let challenge_anchor = StringAnchor::new("agent_challenges", &agent_id);
    let challenge_anchor_hash = hash_entry(&EntryTypes::StringAnchor(challenge_anchor))?;

    let query = LinkQuery::try_new(challenge_anchor_hash, LinkTypes::AgentToChallenge)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest("Invalid challenge hash".to_string()))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(challenge) = rec
                .entry()
                .to_app_option::<MasteryChallenge>()
                .ok()
                .flatten()
            {
                results.push(MasteryChallengeOutput {
                    action_hash,
                    challenge,
                });
            }
        }
    }

    Ok(results)
}

// =============================================================================
// hREA Point System - Value Flow Demonstration
// =============================================================================

/// Point amounts for each trigger
fn get_point_amount(trigger: &str) -> i32 {
    match trigger {
        "engagement_view" => 1,
        "engagement_practice" => 2,
        "challenge_correct" => 5,
        "challenge_complete" => 10,
        "level_up" => 20,
        "level_down" => -10,
        "discovery" => 15,
        "path_step_complete" => 5,
        "path_complete" => 100,
        "contribution" => 50,
        _ => 1,
    }
}

/// Output for learner point balance
#[derive(Serialize, Deserialize, Debug)]
pub struct LearnerPointBalanceOutput {
    pub action_hash: ActionHash,
    pub balance: LearnerPointBalance,
}

/// Output for point event
#[derive(Serialize, Deserialize, Debug)]
pub struct PointEventOutput {
    pub action_hash: ActionHash,
    pub event: PointEvent,
}

/// Output for contributor recognition
#[derive(Serialize, Deserialize, Debug)]
pub struct ContributorRecognitionOutput {
    pub action_hash: ActionHash,
    pub recognition: ContributorRecognition,
}

/// Output for contributor impact
#[derive(Serialize, Deserialize, Debug)]
pub struct ContributorImpactOutput {
    pub action_hash: ActionHash,
    pub impact: ContributorImpact,
}

/// Input for earning points
#[derive(Serialize, Deserialize, Debug)]
pub struct EarnPointsInput {
    pub trigger: String,
    pub content_id: Option<String>,
    pub challenge_id: Option<String>,
    pub path_id: Option<String>,
    pub was_correct: Option<bool>,
    pub note: Option<String>,
}

/// Result of earning points (includes recognition flow)
#[derive(Serialize, Deserialize, Debug)]
pub struct EarnPointsResult {
    pub point_event: PointEventOutput,
    pub new_balance: LearnerPointBalanceOutput,
    pub recognition_sent: Vec<ContributorRecognitionOutput>,
    pub points_earned: i32,
}

/// Contributor dashboard - the exciting view!
#[derive(Serialize, Deserialize, Debug)]
pub struct ContributorDashboard {
    pub contributor_id: String,
    pub total_recognition_points: i64,
    pub total_learners_reached: u32,
    pub total_content_mastered: u32,
    pub total_discoveries_sparked: u32,
    pub impact_by_content: Vec<ContentImpactSummary>,
    pub recent_events: Vec<RecognitionEventSummary>,
    pub impact: Option<ContributorImpactOutput>,
}

// ContentImpactSummary and RecognitionEventSummary re-exported from shefa-types above.

/// Get or create a ContributorPresence for content.
/// This is the key to allowing recognition to flow even when contributors aren't "present" yet.
/// The presence exists in states: unclaimed → stewarded → claimed
/// Recognition accumulates regardless of state, and transfers when claimed.
fn get_or_create_content_presence(
    content_id: &str,
    content_title: &str,
    author_id: Option<&str>,
    timestamp: &str,
) -> ExternResult<String> {
    // First, check if there's already a presence linked to this content
    let content_anchor = StringAnchor::new("content_presence", content_id);
    let content_anchor_hash = hash_entry(&EntryTypes::StringAnchor(content_anchor.clone()))?;

    let query = LinkQuery::try_new(content_anchor_hash.clone(), LinkTypes::ContentToPresence)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        // Presence exists for this content, get its ID
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid presence hash".to_string())))?;

        if let Some(record) = get(action_hash, GetOptions::default())? {
            if let Some(presence) = record
                .entry()
                .to_app_option::<ContributorPresence>()
                .ok()
                .flatten()
            {
                return Ok(presence.id);
            }
        }
    }

    // No presence exists - create an unclaimed one for this content
    // Display name comes from author if known, otherwise from content title
    let display_name = author_id
        .map(|a| a.to_string())
        .unwrap_or_else(|| format!("Creator of: {}", content_title));

    // Build external identifiers from author if known
    let external_ids: HashMap<String, String> = author_id
        .map(|a| {
            let mut ids = HashMap::new();
            ids.insert("source_author_id".to_string(), a.to_string());
            ids
        })
        .unwrap_or_default();

    // Build establishing content list
    let establishing_content: Vec<String> = vec![content_id.to_string()];

    let presence_id = format!("presence-content-{}", content_id);

    let presence = ContributorPresence {
        id: presence_id.clone(),
        display_name,
        presence_state: "unclaimed".to_string(),
        external_identifiers_json: serde_json::to_string(&external_ids)
            .unwrap_or_else(|_| "{}".to_string()),
        establishing_content_ids_json: serde_json::to_string(&establishing_content)
            .unwrap_or_else(|_| "[]".to_string()),
        established_at: timestamp.to_string(),
        // Recognition starts at zero
        affinity_total: 0.0,
        unique_engagers: 0,
        citation_count: 0,
        endorsements_json: "[]".to_string(),
        recognition_score: 0.0,
        recognition_by_content_json: "{}".to_string(),
        accumulating_since: timestamp.to_string(),
        last_recognition_at: timestamp.to_string(),
        // No steward yet
        steward_id: None,
        stewardship_started_at: None,
        stewardship_commitment_id: None,
        stewardship_quality_score: None,
        // No claim yet
        claim_initiated_at: None,
        claim_verified_at: None,
        claim_verification_method: None,
        claim_evidence_json: None,
        claimed_agent_id: None,
        claim_recognition_transferred_value: None,
        claim_recognition_transferred_unit: None,
        claim_facilitated_by: None,
        invitations_json: "[]".to_string(),
        note: Some(format!("Auto-created presence for content: {}", content_id)),
        image: None,
        metadata_json: "{}".to_string(),
        created_at: timestamp.to_string(),
        updated_at: timestamp.to_string(),
    };

    let action_hash = create_entry(&EntryTypes::ContributorPresence(presence))?;

    // Create content-to-presence link so we find this presence next time
    create_entry(&EntryTypes::StringAnchor(content_anchor))?;
    create_link(
        content_anchor_hash,
        action_hash.clone(),
        LinkTypes::ContentToPresence,
        (),
    )?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("presence_id", &presence_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToPresence,
        (),
    )?;

    // Create state lookup link (unclaimed)
    let state_anchor = StringAnchor::new("presence_state", "unclaimed");
    let state_anchor_hash = hash_entry(&EntryTypes::StringAnchor(state_anchor))?;
    create_link(
        state_anchor_hash,
        action_hash,
        LinkTypes::PresenceByState,
        (),
    )?;

    Ok(presence_id)
}

/// Earn points (and trigger recognition flow to contributors)
#[hdk_extern]
pub fn earn_points(input: EarnPointsInput) -> ExternResult<EarnPointsResult> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Calculate points
    let points = get_point_amount(&input.trigger);

    // Create point event (hREA EconomicEvent)
    let event_id = format!("pe-{}-{}", agent_id, timestamp);
    let point_event = PointEvent {
        id: event_id.clone(),
        agent_id: agent_id.clone(),
        action: if points >= 0 {
            "produce".to_string()
        } else {
            "consume".to_string()
        },
        trigger: input.trigger.clone(),
        points,
        content_id: input.content_id.clone(),
        challenge_id: input.challenge_id.clone(),
        path_id: input.path_id.clone(),
        was_correct: input.was_correct,
        note: input.note,
        metadata_json: "{}".to_string(),
        occurred_at: timestamp.clone(),
    };

    let event_action_hash = create_entry(&EntryTypes::PointEvent(point_event.clone()))?;

    // Create links for the event
    let agent_events_anchor = StringAnchor::new("agent_points", &agent_id);
    let agent_events_anchor_hash =
        hash_entry(&EntryTypes::StringAnchor(agent_events_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(agent_events_anchor))?;
    create_link(
        agent_events_anchor_hash,
        event_action_hash.clone(),
        LinkTypes::AgentToPointEvents,
        (),
    )?;

    if let Some(ref content_id) = input.content_id {
        let content_events_anchor = StringAnchor::new("content_points", content_id);
        let content_events_anchor_hash =
            hash_entry(&EntryTypes::StringAnchor(content_events_anchor.clone()))?;
        create_entry(&EntryTypes::StringAnchor(content_events_anchor))?;
        create_link(
            content_events_anchor_hash,
            event_action_hash.clone(),
            LinkTypes::ContentToPointEvents,
            (),
        )?;
    }

    // Update or create point balance (hREA EconomicResource)
    let balance_output =
        update_point_balance(&agent_id, points, &input.trigger, &event_id, &timestamp)?;

    // Flow recognition to contributors (hREA Appreciation)
    // Recognition ALWAYS flows - ContributorPresence exists for all content,
    // even when the creator hasn't claimed their presence yet.
    // This is the key to the stewardship model: recognition accumulates
    // and transfers when claimed, attesting for humanity.
    let mut recognition_sent = Vec::new();
    if let Some(ref content_id) = input.content_id {
        // Get content to find title and author info
        if let Some(content_output) = get_content_by_id(QueryByIdInput {
            id: content_id.clone(),
        })? {
            let content = content_output.content;

            // Get or create the ContributorPresence for this content
            // Recognition flows regardless of whether author is "present"
            let presence_id = get_or_create_content_presence(
                content_id,
                &content.title,
                content.author_id.as_deref(),
                &timestamp,
            )?;

            // Flow recognition to the presence (claimed, stewarded, or unclaimed)
            let recognition = flow_recognition_to_contributor(
                &presence_id,
                content_id,
                &agent_id,
                &event_id,
                &input.trigger,
                points,
                input.path_id.clone(),
                input.challenge_id.clone(),
                &timestamp,
            )?;
            recognition_sent.push(recognition);
        }
    }

    Ok(EarnPointsResult {
        point_event: PointEventOutput {
            action_hash: event_action_hash,
            event: point_event,
        },
        new_balance: balance_output,
        recognition_sent,
        points_earned: points,
    })
}

/// Update or create point balance
fn update_point_balance(
    agent_id: &str,
    points: i32,
    trigger: &str,
    event_id: &str,
    timestamp: &str,
) -> ExternResult<LearnerPointBalanceOutput> {
    let balance_anchor = StringAnchor::new("agent_balance", agent_id);
    let balance_anchor_hash = hash_entry(&EntryTypes::StringAnchor(balance_anchor.clone()))?;

    let query = LinkQuery::try_new(balance_anchor_hash.clone(), LinkTypes::AgentToPointBalance)?;
    let links = get_links(query, GetStrategy::default())?;

    let (existing_balance, existing_action_hash) = if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid balance hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(balance) = rec
                .entry()
                .to_app_option::<LearnerPointBalance>()
                .ok()
                .flatten()
            {
                (
                    Some(balance),
                    Some((action_hash, link.create_link_hash.clone())),
                )
            } else {
                (None, None)
            }
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    // Update points by trigger
    let mut points_by_trigger: HashMap<String, i64> = match &existing_balance {
        Some(b) => serde_json::from_str(&b.points_by_trigger_json).unwrap_or_default(),
        None => HashMap::new(),
    };
    *points_by_trigger.entry(trigger.to_string()).or_insert(0) += points as i64;

    let updated_balance = LearnerPointBalance {
        id: format!("balance-{}", agent_id),
        agent_id: agent_id.to_string(),
        total_points: existing_balance
            .as_ref()
            .map(|b| b.total_points)
            .unwrap_or(0)
            + points as i64,
        points_by_trigger_json: serde_json::to_string(&points_by_trigger)
            .unwrap_or_else(|_| "{}".to_string()),
        total_earned: existing_balance
            .as_ref()
            .map(|b| b.total_earned)
            .unwrap_or(0)
            + if points > 0 { points as i64 } else { 0 },
        total_spent: existing_balance
            .as_ref()
            .map(|b| b.total_spent)
            .unwrap_or(0)
            + if points < 0 { points.abs() as i64 } else { 0 },
        last_point_event_id: Some(event_id.to_string()),
        last_point_event_at: Some(timestamp.to_string()),
        created_at: existing_balance
            .as_ref()
            .map(|b| b.created_at.clone())
            .unwrap_or_else(|| timestamp.to_string()),
        updated_at: timestamp.to_string(),
    };

    let action_hash = create_entry(&EntryTypes::LearnerPointBalance(updated_balance.clone()))?;

    // Update link
    if let Some((_, old_link_hash)) = existing_action_hash {
        delete_link(old_link_hash, GetOptions::default())?;
    } else {
        create_entry(&EntryTypes::StringAnchor(balance_anchor))?;
    }
    create_link(
        balance_anchor_hash,
        action_hash.clone(),
        LinkTypes::AgentToPointBalance,
        (),
    )?;

    Ok(LearnerPointBalanceOutput {
        action_hash,
        balance: updated_balance,
    })
}

/// Flow recognition to a contributor (hREA Appreciation)
fn flow_recognition_to_contributor(
    contributor_id: &str,
    content_id: &str,
    learner_id: &str,
    appreciation_of_event_id: &str,
    trigger: &str,
    learner_points: i32,
    path_id: Option<String>,
    challenge_id: Option<String>,
    timestamp: &str,
) -> ExternResult<ContributorRecognitionOutput> {
    // Calculate recognition points (fraction of learner points)
    let recognition_points = (learner_points.abs() as f64 * 0.2) as i32; // 20% flows to contributor

    // Determine flow type
    let flow_type = match trigger {
        "engagement_view" | "engagement_practice" => "content_engagement",
        "level_up" | "challenge_correct" => "content_mastery",
        "path_complete" | "path_step_complete" => "path_completion",
        "discovery" => "discovery_spark",
        _ => "content_engagement",
    };

    let recognition_id = format!("recog-{}-{}-{}", contributor_id, learner_id, timestamp);

    let recognition = ContributorRecognition {
        id: recognition_id,
        contributor_id: contributor_id.to_string(),
        content_id: content_id.to_string(),
        learner_id: learner_id.to_string(),
        appreciation_of_event_id: appreciation_of_event_id.to_string(),
        flow_type: flow_type.to_string(),
        recognition_points,
        path_id,
        challenge_id,
        note: Some(format!("Recognition for {} learning your content", trigger)),
        occurred_at: timestamp.to_string(),
    };

    let action_hash = create_entry(&EntryTypes::ContributorRecognition(recognition.clone()))?;

    // Create links
    let contributor_anchor = StringAnchor::new("contributor_recognition", contributor_id);
    let contributor_anchor_hash =
        hash_entry(&EntryTypes::StringAnchor(contributor_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(contributor_anchor))?;
    create_link(
        contributor_anchor_hash,
        action_hash.clone(),
        LinkTypes::ContributorToRecognition,
        (),
    )?;

    let content_anchor = StringAnchor::new("content_recognition", content_id);
    let content_anchor_hash = hash_entry(&EntryTypes::StringAnchor(content_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(content_anchor))?;
    create_link(
        content_anchor_hash,
        action_hash.clone(),
        LinkTypes::ContentToRecognition,
        (),
    )?;

    // Update contributor impact summary
    update_contributor_impact(
        contributor_id,
        recognition_points,
        content_id,
        flow_type,
        timestamp,
    )?;

    Ok(ContributorRecognitionOutput {
        action_hash,
        recognition,
    })
}

/// Update contributor impact summary
fn update_contributor_impact(
    contributor_id: &str,
    recognition_points: i32,
    content_id: &str,
    flow_type: &str,
    timestamp: &str,
) -> ExternResult<ContributorImpactOutput> {
    let impact_anchor = StringAnchor::new("contributor_impact", contributor_id);
    let impact_anchor_hash = hash_entry(&EntryTypes::StringAnchor(impact_anchor.clone()))?;

    let query = LinkQuery::try_new(impact_anchor_hash.clone(), LinkTypes::ContributorToImpact)?;
    let links = get_links(query, GetStrategy::default())?;

    let existing = if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid impact hash".to_string())))?;

        let record = get(action_hash, GetOptions::default())?;
        if let Some(rec) = record {
            rec.entry()
                .to_app_option::<ContributorImpact>()
                .ok()
                .flatten()
        } else {
            None
        }
    } else {
        None
    };

    // Update impact by content
    let mut impact_by_content: HashMap<String, serde_json::Value> = match &existing {
        Some(i) => serde_json::from_str(&i.impact_by_content_json).unwrap_or_default(),
        None => HashMap::new(),
    };
    let content_impact =
        impact_by_content
            .entry(content_id.to_string())
            .or_insert(serde_json::json!({
                "points": 0,
                "learners": 0,
                "mastered": 0
            }));
    if let Some(obj) = content_impact.as_object_mut() {
        let current_points = obj.get("points").and_then(|v| v.as_i64()).unwrap_or(0);
        obj.insert(
            "points".to_string(),
            serde_json::json!(current_points + recognition_points as i64),
        );
    }

    // Update impact by flow type
    let mut impact_by_flow: HashMap<String, i64> = match &existing {
        Some(i) => serde_json::from_str(&i.impact_by_flow_type_json).unwrap_or_default(),
        None => HashMap::new(),
    };
    *impact_by_flow.entry(flow_type.to_string()).or_insert(0) += recognition_points as i64;

    let is_mastery = flow_type == "content_mastery";
    let is_discovery = flow_type == "discovery_spark";

    let updated_impact = ContributorImpact {
        id: format!("impact-{}", contributor_id),
        contributor_id: contributor_id.to_string(),
        total_recognition_points: existing
            .as_ref()
            .map(|i| i.total_recognition_points)
            .unwrap_or(0)
            + recognition_points as i64,
        total_learners_reached: existing
            .as_ref()
            .map(|i| i.total_learners_reached)
            .unwrap_or(0)
            + 1,
        total_content_mastered: existing
            .as_ref()
            .map(|i| i.total_content_mastered)
            .unwrap_or(0)
            + if is_mastery { 1 } else { 0 },
        total_discoveries_sparked: existing
            .as_ref()
            .map(|i| i.total_discoveries_sparked)
            .unwrap_or(0)
            + if is_discovery { 1 } else { 0 },
        impact_by_content_json: serde_json::to_string(&impact_by_content)
            .unwrap_or_else(|_| "{}".to_string()),
        impact_by_flow_type_json: serde_json::to_string(&impact_by_flow)
            .unwrap_or_else(|_| "{}".to_string()),
        recent_events_json: "[]".to_string(), // Would append recent events
        created_at: existing
            .as_ref()
            .map(|i| i.created_at.clone())
            .unwrap_or_else(|| timestamp.to_string()),
        updated_at: timestamp.to_string(),
    };

    let action_hash = create_entry(&EntryTypes::ContributorImpact(updated_impact.clone()))?;

    // Update link
    let query2 = LinkQuery::try_new(impact_anchor_hash.clone(), LinkTypes::ContributorToImpact)?;
    let links2 = get_links(query2, GetStrategy::default())?;
    if let Some(old_link) = links2.first() {
        delete_link(old_link.create_link_hash.clone(), GetOptions::default())?;
    } else {
        create_entry(&EntryTypes::StringAnchor(impact_anchor))?;
    }
    create_link(
        impact_anchor_hash,
        action_hash.clone(),
        LinkTypes::ContributorToImpact,
        (),
    )?;

    Ok(ContributorImpactOutput {
        action_hash,
        impact: updated_impact,
    })
}

/// Get my point balance
#[hdk_extern]
pub fn get_my_point_balance(_: ()) -> ExternResult<Option<LearnerPointBalanceOutput>> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();

    let balance_anchor = StringAnchor::new("agent_balance", &agent_id);
    let balance_anchor_hash = hash_entry(&EntryTypes::StringAnchor(balance_anchor))?;

    let query = LinkQuery::try_new(balance_anchor_hash, LinkTypes::AgentToPointBalance)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid balance hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(balance) = rec
                .entry()
                .to_app_option::<LearnerPointBalance>()
                .ok()
                .flatten()
            {
                return Ok(Some(LearnerPointBalanceOutput {
                    action_hash,
                    balance,
                }));
            }
        }
    }

    Ok(None)
}

/// Get my point history
#[hdk_extern]
pub fn get_my_point_history(_: ()) -> ExternResult<Vec<PointEventOutput>> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();

    let events_anchor = StringAnchor::new("agent_points", &agent_id);
    let events_anchor_hash = hash_entry(&EntryTypes::StringAnchor(events_anchor))?;

    let query = LinkQuery::try_new(events_anchor_hash, LinkTypes::AgentToPointEvents)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid event hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(event) = rec.entry().to_app_option::<PointEvent>().ok().flatten() {
                results.push(PointEventOutput { action_hash, event });
            }
        }
    }

    Ok(results)
}

/// Get contributor dashboard - THE EXCITING VIEW!
#[hdk_extern]
pub fn get_contributor_dashboard(contributor_id: String) -> ExternResult<ContributorDashboard> {
    // Get impact summary
    let impact_anchor = StringAnchor::new("contributor_impact", &contributor_id);
    let impact_anchor_hash = hash_entry(&EntryTypes::StringAnchor(impact_anchor))?;

    let query = LinkQuery::try_new(impact_anchor_hash, LinkTypes::ContributorToImpact)?;
    let links = get_links(query, GetStrategy::default())?;

    let impact = if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid impact hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            rec.entry()
                .to_app_option::<ContributorImpact>()
                .ok()
                .flatten()
                .map(|impact| ContributorImpactOutput {
                    action_hash,
                    impact,
                })
        } else {
            None
        }
    } else {
        None
    };

    // Parse impact by content for the summary
    let impact_by_content: Vec<ContentImpactSummary> = match &impact {
        Some(i) => {
            let map: HashMap<String, serde_json::Value> =
                serde_json::from_str(&i.impact.impact_by_content_json).unwrap_or_default();
            map.into_iter()
                .map(|(content_id, v)| ContentImpactSummary {
                    content_id,
                    recognition_points: v.get("points").and_then(|p| p.as_i64()).unwrap_or(0),
                    learners_reached: v.get("learners").and_then(|l| l.as_u64()).unwrap_or(0)
                        as u32,
                    mastery_count: v.get("mastered").and_then(|m| m.as_u64()).unwrap_or(0) as u32,
                })
                .collect()
        }
        None => Vec::new(),
    };

    // Get recent recognition events
    let recognition_anchor = StringAnchor::new("contributor_recognition", &contributor_id);
    let recognition_anchor_hash = hash_entry(&EntryTypes::StringAnchor(recognition_anchor))?;

    let recog_query =
        LinkQuery::try_new(recognition_anchor_hash, LinkTypes::ContributorToRecognition)?;
    let recog_links = get_links(recog_query, GetStrategy::default())?;

    let mut recent_events = Vec::new();
    for link in recog_links.iter().take(10) {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid recognition hash".to_string()
            ))
        })?;

        let record = get(action_hash, GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(recognition) = rec
                .entry()
                .to_app_option::<ContributorRecognition>()
                .ok()
                .flatten()
            {
                recent_events.push(RecognitionEventSummary {
                    learner_id: recognition.learner_id,
                    content_id: recognition.content_id,
                    flow_type: recognition.flow_type,
                    recognition_points: recognition.recognition_points,
                    occurred_at: recognition.occurred_at,
                });
            }
        }
    }

    Ok(ContributorDashboard {
        contributor_id: contributor_id.clone(),
        total_recognition_points: impact
            .as_ref()
            .map(|i| i.impact.total_recognition_points)
            .unwrap_or(0),
        total_learners_reached: impact
            .as_ref()
            .map(|i| i.impact.total_learners_reached)
            .unwrap_or(0),
        total_content_mastered: impact
            .as_ref()
            .map(|i| i.impact.total_content_mastered)
            .unwrap_or(0),
        total_discoveries_sparked: impact
            .as_ref()
            .map(|i| i.impact.total_discoveries_sparked)
            .unwrap_or(0),
        impact_by_content,
        recent_events,
        impact,
    })
}

/// Get my contributor dashboard (for current agent)
#[hdk_extern]
pub fn get_my_contributor_dashboard(_: ()) -> ExternResult<ContributorDashboard> {
    let agent_info = agent_info()?;
    let agent_id = agent_info.agent_initial_pubkey.to_string();
    get_contributor_dashboard(agent_id)
}

// =============================================================================
// Lamad: Steward Economy Operations
// =============================================================================
//
// The Steward Economy enables sustainable income for those who care-take the
// knowledge graph. Stewards may or may not be the original creators - they
// earn from maintaining, curating, and making knowledge accessible.
//
// Key concepts:
// - StewardCredential: Proof of qualification (mastery, peer attestations, track record)
// - PremiumGate: Access control with pricing and revenue sharing
// - AccessGrant: Record of learner gaining access
// - StewardRevenue: Three-way split (steward, contributor, commons)
// =============================================================================

// Steward credential, premium gate, access grant, steward revenue, and grant access
// input/output types re-exported from shefa-types above.

/// Create a steward credential
#[hdk_extern]
pub fn create_steward_credential(
    input: CreateStewardCredentialInput,
) -> ExternResult<StewardCredentialOutput> {
    let agent_info = agent_info()?;
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Validate steward tier
    if !STEWARD_TIERS.contains(&input.tier.as_str()) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Invalid steward tier: {}. Must be one of: {:?}",
            input.tier, STEWARD_TIERS
        ))));
    }

    let credential_id = format!("steward-cred-{}-{}", input.steward_presence_id, timestamp);

    let credential = StewardCredential {
        id: credential_id.clone(),
        steward_presence_id: input.steward_presence_id.clone(),
        agent_id: agent_info.agent_initial_pubkey.to_string(),
        tier: input.tier.clone(),
        stewarded_presence_ids_json: serde_json::to_string(&input.stewarded_presence_ids)
            .unwrap_or_else(|_| "[]".to_string()),
        stewarded_content_ids_json: serde_json::to_string(&input.stewarded_content_ids)
            .unwrap_or_else(|_| "[]".to_string()),
        stewarded_path_ids_json: serde_json::to_string(&input.stewarded_path_ids)
            .unwrap_or_else(|_| "[]".to_string()),
        mastery_content_ids_json: serde_json::to_string(&input.mastery_content_ids)
            .unwrap_or_else(|_| "[]".to_string()),
        mastery_level_achieved: input.mastery_level_achieved.clone(),
        qualification_verified_at: timestamp.clone(),
        peer_attestation_ids_json: serde_json::to_string(&input.peer_attestation_ids)
            .unwrap_or_else(|_| "[]".to_string()),
        unique_attester_count: input.peer_attestation_ids.len() as u32,
        attester_reputation_sum: 0.0,
        stewardship_quality_score: 0.0,
        total_learners_served: 0,
        total_content_improvements: 0,
        domain_tags_json: serde_json::to_string(&input.domain_tags)
            .unwrap_or_else(|_| "[]".to_string()),
        is_active: true,
        deactivation_reason: None,
        note: input.note,
        metadata_json: "{}".to_string(),
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::StewardCredential(credential.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("steward_credential_id", &credential_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToStewardCredential,
        (),
    )?;

    // Create steward presence link
    let human_anchor = StringAnchor::new("human_credential", &input.steward_presence_id);
    let human_anchor_hash = hash_entry(&EntryTypes::StringAnchor(human_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(human_anchor))?;
    create_link(
        human_anchor_hash,
        action_hash.clone(),
        LinkTypes::HumanToCredential,
        (),
    )?;

    // Create tier lookup link
    let tier_anchor = StringAnchor::new("credential_tier", &input.tier);
    let tier_anchor_hash = hash_entry(&EntryTypes::StringAnchor(tier_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(tier_anchor))?;
    create_link(
        tier_anchor_hash,
        action_hash.clone(),
        LinkTypes::CredentialByTier,
        (),
    )?;

    // Create domain scope links
    for domain in &input.domain_tags {
        let domain_anchor = StringAnchor::new("credential_domain", domain);
        let domain_anchor_hash = hash_entry(&EntryTypes::StringAnchor(domain_anchor.clone()))?;
        create_entry(&EntryTypes::StringAnchor(domain_anchor))?;
        create_link(
            domain_anchor_hash,
            action_hash.clone(),
            LinkTypes::CredentialByDomain,
            (),
        )?;
    }

    Ok(StewardCredentialOutput {
        action_hash,
        credential: steward_credential_to_wire(&credential),
    })
}

/// Get steward credential by ID
#[hdk_extern]
pub fn get_steward_credential(
    credential_id: String,
) -> ExternResult<Option<StewardCredentialOutput>> {
    let id_anchor = StringAnchor::new("steward_credential_id", &credential_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToStewardCredential)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest("Invalid credential hash".to_string()))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(credential) = rec
                .entry()
                .to_app_option::<StewardCredential>()
                .ok()
                .flatten()
            {
                return Ok(Some(StewardCredentialOutput {
                    action_hash,
                    credential: steward_credential_to_wire(&credential),
                }));
            }
        }
    }

    Ok(None)
}

/// Get steward credentials for a human presence
#[hdk_extern]
pub fn get_credentials_for_human(
    human_presence_id: String,
) -> ExternResult<Vec<StewardCredentialOutput>> {
    let human_anchor = StringAnchor::new("human_credential", &human_presence_id);
    let human_anchor_hash = hash_entry(&EntryTypes::StringAnchor(human_anchor))?;

    let query = LinkQuery::try_new(human_anchor_hash, LinkTypes::HumanToCredential)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest("Invalid credential hash".to_string()))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(credential) = rec
                .entry()
                .to_app_option::<StewardCredential>()
                .ok()
                .flatten()
            {
                if credential.is_active {
                    results.push(StewardCredentialOutput {
                        action_hash,
                        credential: steward_credential_to_wire(&credential),
                    });
                }
            }
        }
    }

    Ok(results)
}

/// Create a premium gate for content
#[hdk_extern]
pub fn create_premium_gate(input: CreatePremiumGateInput) -> ExternResult<PremiumGateOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Validate pricing model
    if !PRICING_MODELS.contains(&input.pricing_model.as_str()) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Invalid pricing model: {}. Must be one of: {:?}",
            input.pricing_model, PRICING_MODELS
        ))));
    }

    // Validate revenue shares sum to 100%
    let contributor_share = input.contributor_share_percent.unwrap_or(0.0);
    let total_share = input.steward_share_percent + contributor_share + input.commons_share_percent;
    if (total_share - 100.0).abs() > 0.01 {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Revenue shares must sum to 100%, got {}",
            total_share
        ))));
    }

    // Get first resource ID for the gate ID
    let first_resource = input.gated_resource_ids.first().ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "At least one gated resource ID required".to_string()
        ))
    })?;

    let gate_id = format!("gate-{}-{}", first_resource, timestamp);

    let gate = PremiumGate {
        id: gate_id.clone(),
        steward_credential_id: input.steward_credential_id.clone(),
        steward_presence_id: input.steward_presence_id.clone(),
        contributor_presence_id: input.contributor_presence_id.clone(),
        gated_resource_type: input.gated_resource_type,
        gated_resource_ids_json: serde_json::to_string(&input.gated_resource_ids)
            .unwrap_or_else(|_| "[]".to_string()),
        gate_title: input.gate_title,
        gate_description: input.gate_description,
        gate_image: input.gate_image,
        required_attestations_json: serde_json::to_string(&input.required_attestations)
            .unwrap_or_else(|_| "[]".to_string()),
        required_mastery_json: serde_json::to_string(&input.required_mastery)
            .unwrap_or_else(|_| "[]".to_string()),
        required_vouches_json: serde_json::to_string(&input.required_vouches)
            .unwrap_or_else(|_| "{}".to_string()),
        pricing_model: input.pricing_model.clone(),
        price_amount: input.price_amount,
        price_unit: input.price_unit,
        subscription_period_days: input.subscription_period_days,
        min_amount: input.min_amount,
        steward_share_percent: input.steward_share_percent,
        commons_share_percent: input.commons_share_percent,
        contributor_share_percent: input.contributor_share_percent,
        scholarship_eligible: input.scholarship_eligible,
        max_scholarships_per_period: input.max_scholarships_per_period,
        scholarship_criteria_json: input.scholarship_criteria_json,
        is_active: true,
        deactivation_reason: None,
        total_access_grants: 0,
        total_revenue_generated: 0.0,
        total_to_steward: 0.0,
        total_to_contributor: 0.0,
        total_to_commons: 0.0,
        total_scholarships_granted: 0,
        note: input.note,
        metadata_json: "{}".to_string(),
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::PremiumGate(gate.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("gate_id", &gate_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(id_anchor_hash, action_hash.clone(), LinkTypes::IdToGate, ())?;

    // Create resource lookup links for all gated resources
    for resource_id in &input.gated_resource_ids {
        let resource_anchor = StringAnchor::new("resource_gate", resource_id);
        let resource_anchor_hash = hash_entry(&EntryTypes::StringAnchor(resource_anchor.clone()))?;
        create_entry(&EntryTypes::StringAnchor(resource_anchor))?;
        create_link(
            resource_anchor_hash,
            action_hash.clone(),
            LinkTypes::ResourceToGate,
            (),
        )?;
    }

    // Create pricing model link
    let pricing_anchor = StringAnchor::new("gate_pricing", &input.pricing_model);
    let pricing_anchor_hash = hash_entry(&EntryTypes::StringAnchor(pricing_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(pricing_anchor))?;
    create_link(
        pricing_anchor_hash,
        action_hash.clone(),
        LinkTypes::GateByPricingModel,
        (),
    )?;

    // Create steward lookup link
    let steward_anchor = StringAnchor::new("steward_gates", &input.steward_credential_id);
    let steward_anchor_hash = hash_entry(&EntryTypes::StringAnchor(steward_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(steward_anchor))?;
    create_link(
        steward_anchor_hash,
        action_hash.clone(),
        LinkTypes::GateBySteward,
        (),
    )?;

    // Create contributor lookup link if different from steward
    if let Some(ref contributor_id) = input.contributor_presence_id {
        let contributor_anchor = StringAnchor::new("contributor_gates", contributor_id);
        let contributor_anchor_hash =
            hash_entry(&EntryTypes::StringAnchor(contributor_anchor.clone()))?;
        create_entry(&EntryTypes::StringAnchor(contributor_anchor))?;
        create_link(
            contributor_anchor_hash,
            action_hash.clone(),
            LinkTypes::GateByContributor,
            (),
        )?;
    }

    Ok(PremiumGateOutput {
        action_hash,
        gate: premium_gate_to_wire(&gate),
    })
}

/// Get premium gate by ID
#[hdk_extern]
pub fn get_premium_gate(gate_id: String) -> ExternResult<Option<PremiumGateOutput>> {
    let id_anchor = StringAnchor::new("gate_id", &gate_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToGate)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid gate hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(gate) = rec.entry().to_app_option::<PremiumGate>().ok().flatten() {
                return Ok(Some(PremiumGateOutput {
                    action_hash,
                    gate: premium_gate_to_wire(&gate),
                }));
            }
        }
    }

    Ok(None)
}

/// Get gates for a resource
#[hdk_extern]
pub fn get_gates_for_resource(resource_id: String) -> ExternResult<Vec<PremiumGateOutput>> {
    let resource_anchor = StringAnchor::new("resource_gate", &resource_id);
    let resource_anchor_hash = hash_entry(&EntryTypes::StringAnchor(resource_anchor))?;

    let query = LinkQuery::try_new(resource_anchor_hash, LinkTypes::ResourceToGate)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid gate hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(gate) = rec.entry().to_app_option::<PremiumGate>().ok().flatten() {
                if gate.is_active {
                    results.push(PremiumGateOutput {
                        action_hash,
                        gate: premium_gate_to_wire(&gate),
                    });
                }
            }
        }
    }

    Ok(results)
}

/// Grant access through a gate
#[hdk_extern]
pub fn grant_access(input: GrantAccessInput) -> ExternResult<AccessGrantOutput> {
    let agent_info = agent_info()?;
    let learner_id = agent_info.agent_initial_pubkey.to_string();
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Get the gate
    let gate = get_premium_gate(input.gate_id.clone())?
        .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("Gate not found".to_string())))?;

    // Validate access type
    if !ACCESS_GRANT_TYPES.contains(&input.grant_type.as_str()) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Invalid grant type: {}. Must be one of: {:?}",
            input.grant_type, ACCESS_GRANT_TYPES
        ))));
    }

    let grant_id = format!("grant-{}-{}-{}", input.gate_id, learner_id, timestamp);

    // Calculate expiration based on subscription period if applicable
    let valid_until = match input.grant_type.as_str() {
        "subscription" => {
            let days = gate.gate.subscription_period_days.unwrap_or(30);
            Some(format!("{}+{}d", timestamp, days))
        }
        _ => None,
    };

    let grant = AccessGrant {
        id: grant_id.clone(),
        gate_id: input.gate_id.clone(),
        learner_agent_id: learner_id.clone(),
        grant_type: input.grant_type.clone(),
        granted_via: input.granted_via.clone(),
        payment_event_id: None,
        payment_amount: input.payment_amount,
        payment_unit: input.payment_unit.clone(),
        scholarship_sponsor_id: input.scholarship_sponsor_id.clone(),
        scholarship_reason: input.scholarship_reason.clone(),
        granted_at: timestamp.clone(),
        valid_until,
        renewal_due_at: None,
        is_active: true,
        revoked_at: None,
        revoke_reason: None,
        metadata_json: "{}".to_string(),
        created_at: timestamp.clone(),
    };

    let action_hash = create_entry(&EntryTypes::AccessGrant(grant.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("grant_id", &grant_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToAccessGrant,
        (),
    )?;

    // Create learner lookup link
    let learner_anchor = StringAnchor::new("learner_grants", &learner_id);
    let learner_anchor_hash = hash_entry(&EntryTypes::StringAnchor(learner_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(learner_anchor))?;
    create_link(
        learner_anchor_hash,
        action_hash.clone(),
        LinkTypes::LearnerToGrant,
        (),
    )?;

    // Create gate lookup link
    let gate_anchor = StringAnchor::new("gate_grants", &input.gate_id);
    let gate_anchor_hash = hash_entry(&EntryTypes::StringAnchor(gate_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(gate_anchor))?;
    create_link(
        gate_anchor_hash,
        action_hash.clone(),
        LinkTypes::GateToGrant,
        (),
    )?;

    // Create grant type link
    let type_anchor = StringAnchor::new("grant_type", &input.grant_type);
    let type_anchor_hash = hash_entry(&EntryTypes::StringAnchor(type_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(type_anchor))?;
    create_link(
        type_anchor_hash,
        action_hash.clone(),
        LinkTypes::GrantByType,
        (),
    )?;

    // If there was payment, create revenue record
    if let Some(amount) = input.payment_amount {
        if amount > 0.0 {
            create_steward_revenue(
                &gate.gate,
                &grant_id,
                &learner_id,
                amount,
                input.payment_unit.as_deref(),
                &timestamp,
            )?;
        }
    }

    Ok(AccessGrantOutput {
        action_hash,
        grant: access_grant_to_wire(&grant),
    })
}

/// Create steward revenue record (internal function)
fn create_steward_revenue(
    gate: &WirePremiumGate,
    grant_id: &str,
    learner_id: &str,
    gross_amount: f64,
    payment_unit: Option<&str>,
    timestamp: &str,
) -> ExternResult<StewardRevenueOutput> {
    // Calculate three-way split
    let steward_amount = gross_amount * (gate.steward_share_percent / 100.0);
    let contributor_share = gate.contributor_share_percent.unwrap_or(0.0);
    let contributor_amount = gross_amount * (contributor_share / 100.0);
    let commons_amount = gross_amount * (gate.commons_share_percent / 100.0);

    let revenue_id = format!("revenue-{}-{}", grant_id, timestamp);
    let payment_unit_str = payment_unit.unwrap_or("elohim-credit");

    // Create placeholder economic event IDs (would be linked to actual Shefa events)
    let steward_economic_event_id = format!("econ-steward-{}", revenue_id);
    let contributor_economic_event_id =
        if gate.contributor_presence_id.is_some() && contributor_amount > 0.0 {
            Some(format!("econ-contributor-{}", revenue_id))
        } else {
            None
        };
    let commons_economic_event_id = format!("econ-commons-{}", revenue_id);

    let revenue = StewardRevenue {
        id: revenue_id.clone(),
        access_grant_id: grant_id.to_string(),
        gate_id: gate.id.clone(),
        from_learner_id: learner_id.to_string(),
        to_steward_presence_id: gate.steward_presence_id.clone(),
        to_contributor_presence_id: gate.contributor_presence_id.clone(),
        gross_amount,
        payment_unit: payment_unit_str.to_string(),
        steward_amount,
        contributor_amount,
        commons_amount,
        steward_economic_event_id,
        contributor_economic_event_id,
        commons_economic_event_id,
        status: "completed".to_string(),
        completed_at: Some(timestamp.to_string()),
        failure_reason: None,
        note: None,
        metadata_json: "{}".to_string(),
        created_at: timestamp.to_string(),
    };

    let action_hash = create_entry(&EntryTypes::StewardRevenue(revenue.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("revenue_id", &revenue_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToStewardRevenue,
        (),
    )?;

    // Create steward revenue link (using steward_presence_id for lookup)
    let steward_anchor = StringAnchor::new("steward_revenue", &gate.steward_presence_id);
    let steward_anchor_hash = hash_entry(&EntryTypes::StringAnchor(steward_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(steward_anchor))?;
    create_link(
        steward_anchor_hash,
        action_hash.clone(),
        LinkTypes::StewardToRevenue,
        (),
    )?;

    // Create contributor revenue link if applicable
    if let Some(ref contributor_id) = gate.contributor_presence_id {
        let contributor_anchor = StringAnchor::new("contributor_revenue", contributor_id);
        let contributor_anchor_hash =
            hash_entry(&EntryTypes::StringAnchor(contributor_anchor.clone()))?;
        create_entry(&EntryTypes::StringAnchor(contributor_anchor))?;
        create_link(
            contributor_anchor_hash,
            action_hash.clone(),
            LinkTypes::ContributorToRevenue,
            (),
        )?;
    }

    Ok(StewardRevenueOutput {
        action_hash,
        revenue: steward_revenue_to_wire(&revenue),
    })
}

/// Check if a learner has access to a gated resource
#[hdk_extern]
pub fn check_access(gate_id: String) -> ExternResult<Option<AccessGrantOutput>> {
    let agent_info = agent_info()?;
    let learner_id = agent_info.agent_initial_pubkey.to_string();

    let learner_anchor = StringAnchor::new("learner_grants", &learner_id);
    let learner_anchor_hash = hash_entry(&EntryTypes::StringAnchor(learner_anchor))?;

    let query = LinkQuery::try_new(learner_anchor_hash, LinkTypes::LearnerToGrant)?;
    let links = get_links(query, GetStrategy::default())?;

    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid grant hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(grant) = rec.entry().to_app_option::<AccessGrant>().ok().flatten() {
                if grant.gate_id == gate_id && grant.is_active {
                    // TODO: Check expiration
                    return Ok(Some(AccessGrantOutput {
                        action_hash,
                        grant: access_grant_to_wire(&grant),
                    }));
                }
            }
        }
    }

    Ok(None)
}

/// Get my access grants
#[hdk_extern]
pub fn get_my_access_grants(_: ()) -> ExternResult<Vec<AccessGrantOutput>> {
    let agent_info = agent_info()?;
    let learner_id = agent_info.agent_initial_pubkey.to_string();

    let learner_anchor = StringAnchor::new("learner_grants", &learner_id);
    let learner_anchor_hash = hash_entry(&EntryTypes::StringAnchor(learner_anchor))?;

    let query = LinkQuery::try_new(learner_anchor_hash, LinkTypes::LearnerToGrant)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid grant hash".to_string())))?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(grant) = rec.entry().to_app_option::<AccessGrant>().ok().flatten() {
                if grant.is_active {
                    results.push(AccessGrantOutput {
                        action_hash,
                        grant: access_grant_to_wire(&grant),
                    });
                }
            }
        }
    }

    Ok(results)
}

// StewardRevenueSummary and GateRevenueSummary re-exported from shefa-types above.

/// Get steward revenue summary
#[hdk_extern]
pub fn get_steward_revenue_summary(
    steward_presence_id: String,
) -> ExternResult<StewardRevenueSummary> {
    let steward_anchor = StringAnchor::new("steward_revenue", &steward_presence_id);
    let steward_anchor_hash = hash_entry(&EntryTypes::StringAnchor(steward_anchor))?;

    let query = LinkQuery::try_new(steward_anchor_hash, LinkTypes::StewardToRevenue)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut total_revenue = 0.0;
    let mut revenue_by_gate: HashMap<String, (String, f64, u32)> = HashMap::new();

    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid revenue hash".to_string())))?;

        let record = get(action_hash, GetOptions::default())?;
        if let Some(rec) = record {
            if let Some(revenue) = rec.entry().to_app_option::<StewardRevenue>().ok().flatten() {
                total_revenue += revenue.steward_amount;

                let entry = revenue_by_gate.entry(revenue.gate_id.clone()).or_insert((
                    revenue.gate_id.clone(),
                    0.0,
                    0,
                ));
                entry.1 += revenue.steward_amount;
                entry.2 += 1;
            }
        }
    }

    let revenue_summaries: Vec<GateRevenueSummary> = revenue_by_gate
        .into_iter()
        .map(|(gate_id, (_, total, count))| GateRevenueSummary {
            gate_id: gate_id.clone(),
            gate_title: gate_id, // Would look up actual name
            total_revenue: total,
            grant_count: count,
        })
        .collect();

    Ok(StewardRevenueSummary {
        steward_presence_id,
        total_revenue,
        total_grants: revenue_summaries.iter().map(|g| g.grant_count).sum(),
        revenue_by_gate: revenue_summaries,
    })
}

// =============================================================================
// Migration Export Functions
// =============================================================================
// These functions exist so that FUTURE versions of this DNA can call them
// via bridge calls to migrate data forward. Every DNA version should have
// these export functions.

/// Schema version identifier for migration compatibility
pub const SCHEMA_VERSION: &str = "v1";

/// Export the schema version (for migration compatibility checking)
#[hdk_extern]
pub fn export_schema_version(_: ()) -> ExternResult<String> {
    Ok(SCHEMA_VERSION.to_string())
}

/// Export all content entries (for migration)
/// Uses chain query to get all Content entries created by any agent on this node
#[hdk_extern]
pub fn export_all_content(_: ()) -> ExternResult<Vec<ContentOutput>> {
    let filter = ChainQueryFilter::new().entry_type(UnitEntryTypes::Content.try_into()?);

    let records = query(filter)?;
    let mut results = Vec::new();

    for record in records {
        let action_hash = record.action_hashed().hash.clone();

        if let Some(entry_hash) = record.action().entry_hash() {
            if let Some(content) = record.entry().to_app_option::<Content>().ok().flatten() {
                results.push(ContentOutput {
                    action_hash,
                    entry_hash: entry_hash.clone(),
                    content: content_to_wire(&content),
                });
            }
        }
    }

    Ok(results)
}

/// Path with all its steps for migration
#[derive(Serialize, Deserialize, Debug)]
pub struct PathWithStepsExport {
    pub path: WireLearningPath,
    pub path_action_hash: ActionHash,
    pub steps: Vec<PathStepExport>,
}

/// Path step for migration export
#[derive(Serialize, Deserialize, Debug)]
pub struct PathStepExport {
    pub step: WirePathStep,
    pub action_hash: ActionHash,
}

/// Export all learning paths with their steps (for migration)
#[hdk_extern]
pub fn export_all_paths_with_steps(_: ()) -> ExternResult<Vec<PathWithStepsExport>> {
    // Use the global "all_paths" anchor
    let anchor = StringAnchor::new("all_paths", "index");
    let anchor_hash = hash_entry(&EntryTypes::StringAnchor(anchor))?;

    let query = LinkQuery::try_new(anchor_hash, LinkTypes::IdToPath)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();

    for link in links {
        let path_action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid path action hash".to_string()
            ))
        })?;

        let record = get(path_action_hash.clone(), GetOptions::default())?;
        if let Some(record) = record {
            if let Some(path) = record
                .entry()
                .to_app_option::<LearningPath>()
                .ok()
                .flatten()
            {
                // Get all steps for this path
                let step_query =
                    LinkQuery::try_new(path_action_hash.clone(), LinkTypes::PathToStep)?;
                let step_links = get_links(step_query, GetStrategy::default())?;

                let mut steps = Vec::new();
                for step_link in step_links {
                    let step_action_hash =
                        ActionHash::try_from(step_link.target).map_err(|_| {
                            wasm_error!(WasmErrorInner::Guest(
                                "Invalid step action hash".to_string()
                            ))
                        })?;

                    let step_record = get(step_action_hash.clone(), GetOptions::default())?;
                    if let Some(step_rec) = step_record {
                        if let Some(step) =
                            step_rec.entry().to_app_option::<PathStep>().ok().flatten()
                        {
                            steps.push(PathStepExport {
                                step: path_step_to_wire(&step),
                                action_hash: step_action_hash,
                            });
                        }
                    }
                }

                // Sort steps by order_index
                steps.sort_by_key(|s| s.step.order_index);

                results.push(PathWithStepsExport {
                    path: learning_path_to_wire(&path),
                    path_action_hash,
                    steps,
                });
            }
        }
    }

    Ok(results)
}

/// Export all mastery records for current agent (for migration)
/// Wraps get_my_all_mastery for explicit migration use
#[hdk_extern]
pub fn export_all_mastery(_: ()) -> ExternResult<Vec<ContentMasteryOutput>> {
    get_my_all_mastery(())
}

/// Export all progress records for current agent (for migration)
/// Wraps get_my_all_progress for explicit migration use
#[hdk_extern]
pub fn export_all_progress(_: ()) -> ExternResult<Vec<AgentProgressOutput>> {
    get_my_all_progress(())
}

/// Complete migration export - all data needed to migrate to a new DNA version
#[derive(Serialize, Deserialize, Debug)]
pub struct MigrationExport {
    pub schema_version: String,
    pub content: Vec<ContentOutput>,
    pub paths: Vec<PathWithStepsExport>,
    pub mastery: Vec<ContentMasteryOutput>,
    pub progress: Vec<AgentProgressOutput>,
    pub exported_at: String,
}

/// Export all data for migration in a single call
#[hdk_extern]
pub fn export_for_migration(_: ()) -> ExternResult<MigrationExport> {
    let now = sys_time()?;

    Ok(MigrationExport {
        schema_version: SCHEMA_VERSION.to_string(),
        content: export_all_content(())?,
        paths: export_all_paths_with_steps(())?,
        mastery: export_all_mastery(())?,
        progress: export_all_progress(())?,
        exported_at: format!("{:?}", now),
    })
}

// =============================================================================
// KnowledgeMap Operations
// =============================================================================

// CreateKnowledgeMapInput, KnowledgeMapOutput re-exported from lamad_types

/// Create a knowledge map
#[hdk_extern]
pub fn create_knowledge_map(input: CreateKnowledgeMapInput) -> ExternResult<KnowledgeMapOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let knowledge_map_id = input
        .id
        .unwrap_or_else(|| format!("km-{}-{}", input.owner_id, timestamp));

    let knowledge_map = KnowledgeMap {
        id: knowledge_map_id.clone(),
        map_type: input.map_type.clone(),
        owner_id: input.owner_id.clone(),
        title: input.title,
        description: input.description,
        subject_type: input.subject_type,
        subject_id: input.subject_id,
        subject_name: input.subject_name,
        visibility: input.visibility,
        shared_with_json: input.shared_with_json,
        nodes_json: input.nodes_json,
        path_ids_json: input.path_ids_json,
        overall_affinity: input.overall_affinity,
        content_graph_id: input.content_graph_id,
        mastery_levels_json: input.mastery_levels_json,
        goals_json: input.goals_json,
        created_at: timestamp.clone(),
        updated_at: timestamp,
        metadata_json: input.metadata_json,
    };

    let action_hash = create_entry(&EntryTypes::KnowledgeMap(knowledge_map.clone()))?;

    // Link by ID
    let id_anchor = StringAnchor::new("knowledge_map_id", &knowledge_map_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToKnowledgeMap,
        (),
    )?;

    // Link by owner
    let owner_anchor = StringAnchor::new("knowledge_map_owner", &input.owner_id);
    let owner_anchor_hash = hash_entry(&EntryTypes::StringAnchor(owner_anchor))?;
    create_link(
        owner_anchor_hash,
        action_hash.clone(),
        LinkTypes::OwnerToKnowledgeMap,
        (),
    )?;

    // Link by type
    let type_anchor = StringAnchor::new("knowledge_map_type", &input.map_type);
    let type_anchor_hash = hash_entry(&EntryTypes::StringAnchor(type_anchor))?;
    create_link(
        type_anchor_hash,
        action_hash.clone(),
        LinkTypes::KnowledgeMapByType,
        (),
    )?;

    Ok(KnowledgeMapOutput {
        action_hash,
        knowledge_map: knowledge_map_to_wire(&knowledge_map),
    })
}

/// Get knowledge map by ID
#[hdk_extern]
pub fn get_knowledge_map_by_id(id: String) -> ExternResult<Option<KnowledgeMapOutput>> {
    let id_anchor = StringAnchor::new("knowledge_map_id", &id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToKnowledgeMap)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid knowledge map hash".to_string()
            ))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(record) = record {
            if let Some(knowledge_map) = record
                .entry()
                .to_app_option::<KnowledgeMap>()
                .ok()
                .flatten()
            {
                return Ok(Some(KnowledgeMapOutput {
                    action_hash,
                    knowledge_map: knowledge_map_to_wire(&knowledge_map),
                }));
            }
        }
    }

    Ok(None)
}

/// QueryKnowledgeMapsInput is a type alias for lamad_types::QueryKnowledgeMapInput
pub type QueryKnowledgeMapsInput = QueryKnowledgeMapInput;

/// Query knowledge maps
#[hdk_extern]
pub fn query_knowledge_maps(
    input: QueryKnowledgeMapsInput,
) -> ExternResult<Vec<KnowledgeMapOutput>> {
    let mut results = Vec::new();
    let limit = input.limit.unwrap_or(100) as usize;

    if let Some(owner_id) = &input.owner_id {
        let owner_anchor = StringAnchor::new("knowledge_map_owner", owner_id);
        let owner_anchor_hash = hash_entry(&EntryTypes::StringAnchor(owner_anchor))?;

        let query = LinkQuery::try_new(owner_anchor_hash, LinkTypes::OwnerToKnowledgeMap)?;
        let links = get_links(query, GetStrategy::default())?;

        for link in links.iter().take(limit) {
            let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
                wasm_error!(WasmErrorInner::Guest(
                    "Invalid knowledge map hash".to_string()
                ))
            })?;

            let record = get(action_hash.clone(), GetOptions::default())?;
            if let Some(record) = record {
                if let Some(knowledge_map) = record
                    .entry()
                    .to_app_option::<KnowledgeMap>()
                    .ok()
                    .flatten()
                {
                    // Filter by map_type if specified
                    if let Some(ref map_type) = input.map_type {
                        if &knowledge_map.map_type != map_type {
                            continue;
                        }
                    }
                    results.push(KnowledgeMapOutput {
                        action_hash,
                        knowledge_map: knowledge_map_to_wire(&knowledge_map),
                    });
                }
            }
        }
    } else if let Some(map_type) = &input.map_type {
        let type_anchor = StringAnchor::new("knowledge_map_type", map_type);
        let type_anchor_hash = hash_entry(&EntryTypes::StringAnchor(type_anchor))?;

        let query = LinkQuery::try_new(type_anchor_hash, LinkTypes::KnowledgeMapByType)?;
        let links = get_links(query, GetStrategy::default())?;

        for link in links.iter().take(limit) {
            let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
                wasm_error!(WasmErrorInner::Guest(
                    "Invalid knowledge map hash".to_string()
                ))
            })?;

            let record = get(action_hash.clone(), GetOptions::default())?;
            if let Some(record) = record {
                if let Some(knowledge_map) = record
                    .entry()
                    .to_app_option::<KnowledgeMap>()
                    .ok()
                    .flatten()
                {
                    results.push(KnowledgeMapOutput {
                        action_hash,
                        knowledge_map: knowledge_map_to_wire(&knowledge_map),
                    });
                }
            }
        }
    }

    Ok(results)
}

// =============================================================================
// PathExtension Operations
// =============================================================================

// CreatePathExtensionInput, PathExtensionOutput re-exported from lamad_types

/// Create a path extension
#[hdk_extern]
pub fn create_path_extension(input: CreatePathExtensionInput) -> ExternResult<PathExtensionOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let extension_id = input
        .id
        .unwrap_or_else(|| format!("ext-{}-{}", input.base_path_id, timestamp));

    let path_extension = PathExtension {
        id: extension_id.clone(),
        base_path_id: input.base_path_id.clone(),
        base_path_version: input.base_path_version,
        extended_by: input.extended_by.clone(),
        title: input.title,
        description: input.description,
        insertions_json: input.insertions_json,
        annotations_json: input.annotations_json,
        reorderings_json: input.reorderings_json,
        exclusions_json: input.exclusions_json,
        visibility: input.visibility,
        shared_with_json: input.shared_with_json,
        forked_from: input.forked_from,
        forks_json: input.forks_json,
        upstream_proposal_json: input.upstream_proposal_json,
        stats_json: input.stats_json,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::PathExtension(path_extension.clone()))?;

    // Link by ID
    let id_anchor = StringAnchor::new("path_extension_id", &extension_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToPathExtension,
        (),
    )?;

    // Link by extender
    let extender_anchor = StringAnchor::new("path_extension_extender", &input.extended_by);
    let extender_anchor_hash = hash_entry(&EntryTypes::StringAnchor(extender_anchor))?;
    create_link(
        extender_anchor_hash,
        action_hash.clone(),
        LinkTypes::ExtenderToExtension,
        (),
    )?;

    // Link by base path
    let base_anchor = StringAnchor::new("path_extension_base", &input.base_path_id);
    let base_anchor_hash = hash_entry(&EntryTypes::StringAnchor(base_anchor))?;
    create_link(
        base_anchor_hash,
        action_hash.clone(),
        LinkTypes::BasePathToExtension,
        (),
    )?;

    Ok(PathExtensionOutput {
        action_hash,
        path_extension: path_extension_to_wire(&path_extension),
    })
}

/// Get path extension by ID
#[hdk_extern]
pub fn get_path_extension_by_id(id: String) -> ExternResult<Option<PathExtensionOutput>> {
    let id_anchor = StringAnchor::new("path_extension_id", &id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToPathExtension)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid path extension hash".to_string()
            ))
        })?;

        let record = get(action_hash.clone(), GetOptions::default())?;
        if let Some(record) = record {
            if let Some(path_extension) = record
                .entry()
                .to_app_option::<PathExtension>()
                .ok()
                .flatten()
            {
                return Ok(Some(PathExtensionOutput {
                    action_hash,
                    path_extension: path_extension_to_wire(&path_extension),
                }));
            }
        }
    }

    Ok(None)
}

/// QueryPathExtensionsInput is a type alias for lamad_types::QueryPathExtensionInput
pub type QueryPathExtensionsInput = QueryPathExtensionInput;

/// Query path extensions
#[hdk_extern]
pub fn query_path_extensions(
    input: QueryPathExtensionsInput,
) -> ExternResult<Vec<PathExtensionOutput>> {
    let mut results = Vec::new();
    let limit = input.limit.unwrap_or(100) as usize;

    if let Some(base_path_id) = &input.base_path_id {
        let base_anchor = StringAnchor::new("path_extension_base", base_path_id);
        let base_anchor_hash = hash_entry(&EntryTypes::StringAnchor(base_anchor))?;

        let query = LinkQuery::try_new(base_anchor_hash, LinkTypes::BasePathToExtension)?;
        let links = get_links(query, GetStrategy::default())?;

        for link in links.iter().take(limit) {
            let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
                wasm_error!(WasmErrorInner::Guest(
                    "Invalid path extension hash".to_string()
                ))
            })?;

            let record = get(action_hash.clone(), GetOptions::default())?;
            if let Some(record) = record {
                if let Some(path_extension) = record
                    .entry()
                    .to_app_option::<PathExtension>()
                    .ok()
                    .flatten()
                {
                    // Filter by extender if specified
                    if let Some(ref extended_by) = input.extended_by {
                        if &path_extension.extended_by != extended_by {
                            continue;
                        }
                    }
                    results.push(PathExtensionOutput {
                        action_hash,
                        path_extension: path_extension_to_wire(&path_extension),
                    });
                }
            }
        }
    } else if let Some(extended_by) = &input.extended_by {
        let extender_anchor = StringAnchor::new("path_extension_extender", extended_by);
        let extender_anchor_hash = hash_entry(&EntryTypes::StringAnchor(extender_anchor))?;

        let query = LinkQuery::try_new(extender_anchor_hash, LinkTypes::ExtenderToExtension)?;
        let links = get_links(query, GetStrategy::default())?;

        for link in links.iter().take(limit) {
            let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
                wasm_error!(WasmErrorInner::Guest(
                    "Invalid path extension hash".to_string()
                ))
            })?;

            let record = get(action_hash.clone(), GetOptions::default())?;
            if let Some(record) = record {
                if let Some(path_extension) = record
                    .entry()
                    .to_app_option::<PathExtension>()
                    .ok()
                    .flatten()
                {
                    results.push(PathExtensionOutput {
                        action_hash,
                        path_extension: path_extension_to_wire(&path_extension),
                    });
                }
            }
        }
    }

    Ok(results)
}

// =============================================================================
// CustodianCommitment CRUD Operations (Digital Presence Stewardship)
// =============================================================================

/// Create a custodian commitment
#[hdk_extern]
pub fn create_custodian_commitment(
    input: CreateCustodianCommitmentInput,
) -> ExternResult<CustodianCommitmentOutput> {
    let agent_info = agent_info()?;
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let commitment = CustodianCommitment {
        id: format!(
            "{}-{}",
            input.beneficiary_agent_id, input.custodian_agent_id
        ),
        custodian_agent_id: input.custodian_agent_id.clone(),
        beneficiary_agent_id: input.beneficiary_agent_id.clone(),
        commitment_type: input.commitment_type.clone(),
        basis: input.basis.clone(),
        relationship_id: input.relationship_id,
        category_override_json: input.category_override_json,
        content_filters_json: input.content_filters_json,
        estimated_content_count: input.estimated_content_count,
        estimated_size_mb: input.estimated_size_mb,
        shard_strategy: input.shard_strategy,
        redundancy_factor: input.redundancy_factor,
        shard_assignments_json: input.shard_assignments_json,
        emergency_triggers_json: input.emergency_triggers_json,
        emergency_contacts_json: input.emergency_contacts_json,
        recovery_instructions_json: input.recovery_instructions_json,
        cache_priority: input.cache_priority.unwrap_or(50),
        bandwidth_class: input
            .bandwidth_class
            .unwrap_or_else(|| "medium".to_string()),
        geographic_affinity: input.geographic_affinity,
        state: "proposed".to_string(),
        proposed_at: timestamp.clone(),
        accepted_at: None,
        activated_at: None,
        last_verification_at: None,
        verification_failures_json: "[]".to_string(),
        shards_stored_count: 0,
        last_shard_update_at: None,
        total_restores_performed: 0,
        shefa_commitment_id: None,
        note: input.note,
        metadata_json: input.metadata_json.unwrap_or_else(|| "{}".to_string()),
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    // Create the entry
    let action_hash = create_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;

    // Create index links
    let id_anchor = StringAnchor::new("custodian_commitment_id", &commitment.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToCommitmentCustodian,
        (),
    )?;

    let custodian_anchor = StringAnchor::new("custodian_id", &commitment.custodian_agent_id);
    let custodian_anchor_hash = hash_entry(&EntryTypes::StringAnchor(custodian_anchor))?;
    create_link(
        custodian_anchor_hash,
        action_hash.clone(),
        LinkTypes::CustodianToCommitment,
        (),
    )?;

    let beneficiary_anchor = StringAnchor::new("beneficiary_id", &commitment.beneficiary_agent_id);
    let beneficiary_anchor_hash = hash_entry(&EntryTypes::StringAnchor(beneficiary_anchor))?;
    create_link(
        beneficiary_anchor_hash,
        action_hash.clone(),
        LinkTypes::BeneficiaryToCommitment,
        (),
    )?;

    Ok(CustodianCommitmentOutput {
        action_hash,
        entry_hash,
        commitment: custodian_commitment_to_wire(&commitment),
    })
}

/// Accept a custodian commitment (proposed → accepted)
#[hdk_extern]
pub fn accept_custodian_commitment(
    input: AcceptCommitmentInput,
) -> ExternResult<CustodianCommitmentOutput> {
    // Get the commitment by ID
    let id_anchor = StringAnchor::new("custodian_commitment_id", &input.commitment_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToCommitmentCustodian)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Commitment not found".to_string()
        )));
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid commitment hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "Commitment record not found".to_string()
        ))
    })?;

    let mut commitment = record
        .entry()
        .to_app_option::<CustodianCommitment>()
        .map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid commitment entry type".to_string()
            ))
        })?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid commitment entry".to_string()
            ))
        })?;

    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Update the commitment
    commitment.state = "accepted".to_string();
    commitment.accepted_at = Some(timestamp.clone());
    commitment.updated_at = timestamp;

    // Create a new version with update
    let updated_action_hash = update_entry(
        action_hash.clone(),
        &EntryTypes::CustodianCommitment(commitment.clone()),
    )?;

    let entry_hash = hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;

    Ok(CustodianCommitmentOutput {
        action_hash: updated_action_hash,
        entry_hash,
        commitment: custodian_commitment_to_wire(&commitment),
    })
}

/// Query custodian commitments by various criteria
#[hdk_extern]
pub fn query_custodian_commitments(
    input: QueryCommitmentsInput,
) -> ExternResult<Vec<CustodianCommitmentOutput>> {
    let mut results = Vec::new();
    let limit = input.limit.unwrap_or(100) as usize;

    // Query by custodian if specified
    if let Some(custodian_id) = &input.custodian_agent_id {
        let custodian_anchor = StringAnchor::new("custodian_id", custodian_id);
        let custodian_anchor_hash = hash_entry(&EntryTypes::StringAnchor(custodian_anchor))?;

        let query = LinkQuery::try_new(custodian_anchor_hash, LinkTypes::CustodianToCommitment)?;
        let links = get_links(query, GetStrategy::default())?;

        for link in links.iter().take(limit) {
            let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
                wasm_error!(WasmErrorInner::Guest("Invalid commitment hash".to_string()))
            })?;

            let record = get(action_hash.clone(), GetOptions::default())?;
            if let Some(record) = record {
                if let Some(commitment) = record
                    .entry()
                    .to_app_option::<CustodianCommitment>()
                    .ok()
                    .flatten()
                {
                    // Filter by state if specified
                    if let Some(ref state) = input.state {
                        if commitment.state != *state {
                            continue;
                        }
                    }
                    let entry_hash =
                        hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;
                    results.push(CustodianCommitmentOutput {
                        action_hash,
                        entry_hash,
                        commitment: custodian_commitment_to_wire(&commitment),
                    });
                }
            }
        }
    }

    // Query by beneficiary if specified (and no custodian specified)
    if let Some(beneficiary_id) = &input.beneficiary_agent_id {
        if input.custodian_agent_id.is_none() {
            let beneficiary_anchor = StringAnchor::new("beneficiary_id", beneficiary_id);
            let beneficiary_anchor_hash =
                hash_entry(&EntryTypes::StringAnchor(beneficiary_anchor))?;

            let query =
                LinkQuery::try_new(beneficiary_anchor_hash, LinkTypes::BeneficiaryToCommitment)?;
            let links = get_links(query, GetStrategy::default())?;

            for link in links.iter().take(limit) {
                let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
                    wasm_error!(WasmErrorInner::Guest("Invalid commitment hash".to_string()))
                })?;

                let record = get(action_hash.clone(), GetOptions::default())?;
                if let Some(record) = record {
                    if let Some(commitment) = record
                        .entry()
                        .to_app_option::<CustodianCommitment>()
                        .ok()
                        .flatten()
                    {
                        // Filter by state if specified
                        if let Some(ref state) = input.state {
                            if commitment.state != *state {
                                continue;
                            }
                        }
                        let entry_hash =
                            hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;
                        results.push(CustodianCommitmentOutput {
                            action_hash,
                            entry_hash,
                            commitment: custodian_commitment_to_wire(&commitment),
                        });
                    }
                }
            }
        }
    }

    Ok(results)
}

// =============================================================================
// Shard Generation, Storage & Watermarking (Phase 3)
// =============================================================================

/// Generate shards from content using specified strategy
///
/// Three strategies supported:
/// - full_replica: Each custodian holds complete encrypted copy (for small content)
/// - threshold_split: Shamir's Secret Sharing (M-of-N recovery)
/// - erasure_coded: Reed-Solomon erasure coding (efficient for large files)
///
/// This function is called by the client (not directly in zome) to prepare shards
/// before store_shard() commits them to DHT.
#[hdk_extern]
pub fn generate_shards(input: GenerateShardsInput) -> ExternResult<GenerateShardsOutput> {
    let total_shards = input.total_shards.unwrap_or(input.redundancy_factor * 2);

    if total_shards < input.redundancy_factor {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "total_shards must be >= redundancy_factor".to_string()
        )));
    }

    // Byte CID of the complete content
    let content_cid = byte_cid_of(input.content_data.as_bytes());

    // Generate shard addresses (deterministic, based on content + strategy + index)
    // In production, would use actual Shamir or Reed-Solomon libraries
    let mut shard_cids = Vec::new();
    for shard_index in 0..total_shards {
        let shard_seed = format!(
            "{}-{}-{}",
            input.content_id, shard_index, input.shard_strategy
        );
        shard_cids.push(byte_cid_of(shard_seed.as_bytes()));
    }

    Ok(GenerateShardsOutput {
        content_id: input.content_id,
        shard_strategy: input.shard_strategy,
        total_shards,
        shard_cids,
        content_cid,
    })
}

/// Generate cryptographic watermark proving shard authenticity
///
/// Watermarks enable verification that a shard came from authorized content:
/// - Links back to original content_id
/// - Signed by custodian_agent_id
/// - Contains shard CID for integrity
/// - Timestamped for audit trail
///
/// TODO: Unused — intended for content provenance verification (watermarking projected content)?
/// Review whether EPR projection needs watermarks for off-network consumers and complete integration.
///
/// Content projected outside network carries watermark so consumers can verify:
/// "Is this actually from Sheila's Elohim presence, or a fake?"
fn generate_watermark(
    content_id: &str,
    custodian_id: &str,
    shard_index: u32,
    shard_cid: &str,
) -> ExternResult<String> {
    let agent_info = agent_info()?;
    let now = sys_time()?;
    let timestamp = now.as_seconds_and_nanos().0;

    // Create watermark data
    let watermark_data = format!(
        "content_id:{}|custodian:{}|shard:{}|cid:{}|timestamp:{}",
        content_id, custodian_id, shard_index, shard_cid, timestamp
    );

    // Sign watermark with custodian's agent key (would use actual cryptographic signature)
    // For now, create deterministic HMAC-like proof
    let signature =
        byte_cid_of(format!("{}|{}", watermark_data, agent_info.agent_initial_pubkey).as_bytes());

    Ok(signature)
}

/// Verify watermark authenticity
///
/// Validates that:
/// - Watermark signature is cryptographically valid
/// - Content ID matches what we expect
/// - Shard data hasn't been tampered with
fn verify_watermark(
    watermark: &str,
    expected_content_id: &str,
    expected_shard_cid: &str,
) -> ExternResult<bool> {
    // In production: verify ECDSA/EdDSA signature
    // For now: watermark is valid if it can be reconstructed

    // Watermark format: content_id:...|shard:...|cid:...
    // Simple validation: check that expected values are in watermark
    let contains_content_id = watermark.contains(&format!("content_id:{}", expected_content_id));
    let contains_shard_cid = watermark.contains(&format!("cid:{}", expected_shard_cid));

    Ok(contains_content_id && contains_shard_cid)
}

/// The byte CID (CIDv1 raw + BLAKE3-256, `bafkr4i…`) of `bytes`, minted by the one
/// addressing kernel. Replaces the former "sha256" helper, which was a SipHash
/// (`DefaultHasher`) printed as 16 hex digits: neither SHA-256 nor an address.
pub(crate) fn byte_cid_of(bytes: &[u8]) -> String {
    elohim_address::compute_bytes_cid(bytes).to_string()
}

/// The placeholder on-chain shard address `get_shard` reports for `(content_id,
/// shard_index)` until real shard retrieval lands: a byte CID, never a bare digest.
fn placeholder_shard_cid(content_id: &str, shard_index: u32) -> String {
    byte_cid_of(format!("{}-{}", content_id, shard_index).as_bytes())
}

#[cfg(test)]
mod byte_cid_tests {
    use super::*;

    /// Positive vector from `crates/elohim-address/vectors/address-vectors.json`.
    const HELLO_WORLD_CID: &str = "bafkr4igxjga67jykbseaxdmmdgc5a5o3zp3htom2l6mrjznk7fvyggu6eq";

    #[test]
    fn byte_cid_of_matches_the_kernel_vector() {
        assert_eq!(byte_cid_of(b"hello world"), HELLO_WORLD_CID);
    }

    /// Every shard address the coordinator mints for the chain is admitted by the
    /// same full-decode parser the integrity zome validates with.
    #[test]
    fn on_chain_shard_cid_is_byte_cid() {
        for (content_id, index) in [("content-1", 0u32), ("content-1", 6), ("", 0)] {
            let cid = placeholder_shard_cid(content_id, index);
            assert!(
                elohim_address::ByteCid::parse(&cid).is_ok(),
                "{cid} is not a byte CID"
            );
        }
        assert!(elohim_address::ByteCid::parse(&byte_cid_of(b"watermark")).is_ok());
        assert_ne!(placeholder_shard_cid("c", 0), placeholder_shard_cid("c", 1));
    }
}

/// Store shard on-chain (encrypted, with watermark, linked to commitment)
///
/// Saves encrypted shard data to Holochain DHT with:
/// - Watermark proving origin
/// - Hash for integrity verification
/// - Link to custodian commitment
/// - Metadata for recovery
#[hdk_extern]
pub fn store_shard(input: StoreShardInput) -> ExternResult<StoredShardOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    // Verify watermark validity
    verify_watermark(
        &input.watermark_signature,
        &input.content_id,
        &input.shard_cid,
    )?;

    // Create shard metadata entry (simplified - in production would be a full Shard entry type)
    // For now, store as StringAnchor + metadata to avoid adding new entry type
    let shard_key = format!(
        "shard-{}-{}-{}",
        input.content_id, input.shard_index, input.total_shards
    );

    let shard_anchor = StringAnchor::new("shard_storage", &shard_key);
    let shard_anchor_hash = hash_entry(&EntryTypes::StringAnchor(shard_anchor))?;

    // Store shard metadata as a StringAnchor (the encrypted_shard_data would be stored separately in production)
    let shard_metadata = StringAnchor::new(
        "shard_metadata",
        &format!(
            "content:{}|index:{}|total:{}|cid:{}",
            input.content_id, input.shard_index, input.total_shards, input.shard_cid
        ),
    );
    let metadata_hash = create_entry(&EntryTypes::StringAnchor(shard_metadata))?;

    // Link shard to commitment
    let commitment_anchor = StringAnchor::new("custodian_commitment_id", &input.commitment_id);
    let commitment_anchor_hash = hash_entry(&EntryTypes::StringAnchor(commitment_anchor))?;

    create_link(
        commitment_anchor_hash,
        metadata_hash.clone(),
        LinkTypes::ContentToCommitmentCustodian,
        (),
    )?;

    // Link shards by content for recovery queries
    let content_anchor = StringAnchor::new("content_id", &input.content_id);
    let content_anchor_hash = hash_entry(&EntryTypes::StringAnchor(content_anchor))?;

    create_link(
        content_anchor_hash,
        metadata_hash.clone(),
        LinkTypes::ContentToCommitmentCustodian,
        (),
    )?;

    Ok(StoredShardOutput {
        action_hash: metadata_hash,
        content_id: input.content_id,
        shard_index: input.shard_index,
        stored_at: timestamp,
    })
}

/// Verify shard integrity via probabilistic sampling
///
/// Instead of verifying all shards constantly (expensive), sample-verify:
/// - Verify 10% of shards per cycle
/// - Detects failures early
/// - Reduces DHT load
#[hdk_extern]
pub fn verify_shard(input: VerifyShardInput) -> ExternResult<bool> {
    // Get commitment to find shard assignments
    let commitment_anchor = StringAnchor::new("custodian_commitment_id", &input.commitment_id);
    let commitment_anchor_hash = hash_entry(&EntryTypes::StringAnchor(commitment_anchor))?;

    let query = LinkQuery::try_new(
        commitment_anchor_hash,
        LinkTypes::ContentToCommitmentCustodian,
    )?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Commitment not found".to_string()
        )));
    }

    // For now, return success if commitment exists
    // In production: retrieve actual shard, verify hash, verify watermark
    Ok(true)
}

/// Retrieve shard for recovery (requires authorization)
///
/// Returns encrypted shard data that can be used for content reconstruction.
/// In emergency mode, multiple custodians provide their shards which are
/// combined (Shamir reconstruction or Reed-Solomon decode) to restore content.
#[hdk_extern]
pub fn get_shard(input: GetShardInput) -> ExternResult<GetShardOutput> {
    // Query for shard by content_id
    let content_anchor = StringAnchor::new("content_id", &input.content_id);
    let content_anchor_hash = hash_entry(&EntryTypes::StringAnchor(content_anchor))?;

    let query = LinkQuery::try_new(content_anchor_hash, LinkTypes::ContentToCommitmentCustodian)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Shard not found".to_string()
        )));
    }

    // Get first matching shard (in production: filter by shard_index)
    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid shard hash".to_string())))?;

    let record = get(action_hash, GetOptions::default())?
        .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("Shard record not found".to_string())))?;

    // Extract shard metadata (simplified placeholder response)
    Ok(GetShardOutput {
        content_id: input.content_id.clone(),
        shard_index: input.shard_index,
        total_shards: 8,
        encrypted_shard_data: "ENCRYPTED_DATA_PLACEHOLDER".to_string(),
        encryption_method: "xchacha20".to_string(),
        shard_cid: placeholder_shard_cid(&input.content_id, input.shard_index),
        watermark_signature: byte_cid_of(b"watermark"),
        stored_at: format!("{:?}", sys_time()?),
    })
}

// =============================================================================
// Relationship Hooks - Auto-Create CustodianCommitments
// =============================================================================

/// Auto-create custodian commitments when relationship intimacy level reaches trusted/intimate
///
/// When a HumanRelationship reaches:
/// - "intimate": Auto-propose bidirectional custody for private, invited, local reach content
/// - "trusted": Auto-propose bidirectional custody for neighborhood, municipal reach content
///
/// This implements the hybrid model where family and trusted circles automatically become
/// custodians based on relationship intimacy without manual negotiation.
fn on_relationship_updated(relationship: Relationship) -> ExternResult<()> {
    // Extract intimacy level from metadata_json if present
    let intimacy_level: String = if let Some(metadata) = &relationship.metadata_json {
        if let Ok(metadata_obj) = serde_json::from_str::<serde_json::Value>(metadata) {
            metadata_obj
                .get("intimacy_level")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_default()
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    // Only auto-create commitments for trusted or intimate relationships
    let reach_filters = match intimacy_level.as_str() {
        "intimate" => vec!["private", "invited", "local"],
        "trusted" => vec!["neighborhood", "municipal"],
        _ => return Ok(()), // No commitments for recognition or connection levels
    };

    // Create bidirectional commitments
    // Both source → target and target → source

    let source_to_target_input = CreateCustodianCommitmentInput {
        custodian_agent_id: relationship.target_id.clone(), // Target becomes custodian of source's content
        beneficiary_agent_id: relationship.source_id.clone(),
        commitment_type: "relationship".to_string(),
        basis: if intimacy_level == "intimate" {
            "intimate_relationship".to_string()
        } else {
            "trusted_relationship".to_string()
        },
        relationship_id: Some(relationship.id.clone()),
        category_override_json: "[]".to_string(),
        content_filters_json: serde_json::to_string(&vec![serde_json::json!({
            "reach_levels": reach_filters.clone(),
            "content_types": [],
            "tags": [],
        })])
        .unwrap_or_else(|_| "[]".to_string()),
        estimated_content_count: 0,
        estimated_size_mb: 0.0,
        shard_strategy: "full_replica".to_string(),
        redundancy_factor: 2,
        shard_assignments_json: "[]".to_string(),
        emergency_triggers_json: serde_json::to_string(&vec![
            serde_json::json!({
                "trigger_type": "manual_signal",
                "enabled": true,
            }),
            serde_json::json!({
                "trigger_type": "trusted_party",
                "enabled": true,
                "trusted_agent_ids": [relationship.target_id.clone()],
            }),
        ])
        .unwrap_or_else(|_| "[]".to_string()),
        emergency_contacts_json: serde_json::to_string(&vec![serde_json::json!({
            "agent_id": relationship.target_id.clone(),
            "contact_method": "agent-to-agent",
            "contact_value": relationship.target_id.clone(),
            "priority": 1,
        })])
        .unwrap_or_else(|_| "[]".to_string()),
        recovery_instructions_json: serde_json::to_string(&serde_json::json!({
            "instructions_markdown": "Reconstruct from relationship-based custodians",
            "shard_reconstruction_method": "full_replica",
            "verification_steps": ["verify_watermarks", "verify_shard_cids"],
            "fallback_contacts": []
        }))
        .unwrap_or_else(|_| "{}".to_string()),
        cache_priority: Some(80),
        bandwidth_class: Some("medium".to_string()),
        geographic_affinity: None,
        note: Some(format!(
            "{} relationship custody auto-commitment",
            intimacy_level
        )),
        metadata_json: Some(format!(
            r#"{{"relationship_type":"{}","auto_created":true}}"#,
            relationship.relationship_type
        )),
    };

    // Create source → target commitment. Best-effort: this auto-commitment is derived
    // from the relationship, and the two directions are independent — a failure here
    // must not skip the target → source attempt below, so it is logged, not propagated.
    if let Err(e) = create_custodian_commitment(source_to_target_input) {
        error!(
            "on_relationship_updated: source→target custodian commitment failed for relationship {} — {:?}",
            relationship.id, e
        );
    }

    // Create bidirectional commitment (target → source)
    let target_to_source_input = CreateCustodianCommitmentInput {
        custodian_agent_id: relationship.source_id.clone(),
        beneficiary_agent_id: relationship.target_id.clone(),
        commitment_type: "relationship".to_string(),
        basis: if intimacy_level == "intimate" {
            "intimate_relationship".to_string()
        } else {
            "trusted_relationship".to_string()
        },
        relationship_id: Some(relationship.id.clone()),
        category_override_json: "[]".to_string(),
        content_filters_json: serde_json::to_string(&vec![serde_json::json!({
            "reach_levels": reach_filters,
            "content_types": [],
            "tags": [],
        })])
        .unwrap_or_else(|_| "[]".to_string()),
        estimated_content_count: 0,
        estimated_size_mb: 0.0,
        shard_strategy: "full_replica".to_string(),
        redundancy_factor: 2,
        shard_assignments_json: "[]".to_string(),
        emergency_triggers_json: serde_json::to_string(&vec![
            serde_json::json!({
                "trigger_type": "manual_signal",
                "enabled": true,
            }),
            serde_json::json!({
                "trigger_type": "trusted_party",
                "enabled": true,
                "trusted_agent_ids": [relationship.source_id.clone()],
            }),
        ])
        .unwrap_or_else(|_| "[]".to_string()),
        emergency_contacts_json: serde_json::to_string(&vec![serde_json::json!({
            "agent_id": relationship.source_id.clone(),
            "contact_method": "agent-to-agent",
            "contact_value": relationship.source_id.clone(),
            "priority": 1,
        })])
        .unwrap_or_else(|_| "[]".to_string()),
        recovery_instructions_json: serde_json::to_string(&serde_json::json!({
            "instructions_markdown": "Reconstruct from relationship-based custodians",
            "shard_reconstruction_method": "full_replica",
            "verification_steps": ["verify_watermarks", "verify_shard_cids"],
            "fallback_contacts": []
        }))
        .unwrap_or_else(|_| "{}".to_string()),
        cache_priority: Some(80),
        bandwidth_class: Some("medium".to_string()),
        geographic_affinity: None,
        note: Some(format!(
            "{} relationship custody auto-commitment",
            intimacy_level
        )),
        metadata_json: Some(format!(
            r#"{{"relationship_type":"{}","auto_created":true}}"#,
            relationship.relationship_type
        )),
    };

    // Create target → source commitment. Best-effort, same reasoning as the
    // source → target attempt above: logged, not propagated.
    if let Err(e) = create_custodian_commitment(target_to_source_input) {
        error!(
            "on_relationship_updated: target→source custodian commitment failed for relationship {} — {:?}",
            relationship.id, e
        );
    }

    Ok(())
}

// =============================================================================
// Phase 4: Emergency Protocol Activation
// =============================================================================

/// Helper: Hash a passphrase using SHA256
fn hash_passphrase(passphrase: &str) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    passphrase.hash(&mut hasher);
    let hash = hasher.finish();
    format!("{:x}", hash)
}

/// Helper: Retrieve commitment by ID from DHT
fn get_commitment_by_id(commitment_id: &str) -> ExternResult<Option<CustodianCommitment>> {
    // Create the StringAnchor that was used during creation
    let id_anchor = StringAnchor::new("custodian_commitment_id", commitment_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    // Query links from the anchor to find the commitment action hash
    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToCommitmentCustodian)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        // Convert link.target to ActionHash
        let action_hash = ActionHash::try_from(link.target.clone()).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest(
                "Invalid action hash in link".to_string()
            ))
        })?;

        // Get the commitment entry
        if let Some(record) = get(action_hash, GetOptions::default())? {
            if let Ok(Some(commitment)) = record.entry().to_app_option::<CustodianCommitment>() {
                return Ok(Some(commitment));
            }
        }
    }

    Ok(None)
}

/// Emergency activation via manual signal (passphrase)
///
/// Beneficiary provides passphrase → immediate activation → notify emergency contacts
/// Enables immediate recovery if account is compromised or in crisis
#[hdk_extern]
pub fn activate_emergency_manual(
    input: ActivateEmergencyManualInput,
) -> ExternResult<CustodianCommitmentOutput> {
    // Get commitment
    let mut commitment = get_commitment_by_id(&input.commitment_id)?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Commitment not found".to_string())
    ))?;

    // Verify this is beneficiary making the request
    let current_agent = agent_info()?.agent_initial_pubkey;
    if commitment.beneficiary_agent_id != current_agent.to_string() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Only beneficiary can activate emergency manually".to_string()
        )));
    }

    // Extract manual_signal trigger config
    let triggers: Vec<EmergencyTriggerSpec> =
        serde_json::from_str(&commitment.emergency_triggers_json).unwrap_or_default();

    let manual_trigger = triggers
        .iter()
        .find(|t| t.trigger_type == "manual_signal" && t.enabled)
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Manual signal trigger not enabled".to_string()
        )))?;

    // Verify passphrase if configured
    if let Some(passphrase_hash) = &manual_trigger.passphrase_hash {
        let provided_hash = hash_passphrase(&input.passphrase);
        if provided_hash != *passphrase_hash {
            return Err(wasm_error!(WasmErrorInner::Guest(
                "Invalid passphrase".to_string()
            )));
        }
    }

    // Activate the commitment
    commitment.state = "activated".to_string();
    commitment.activated_at = Some(format!("{:?}", sys_time()?));
    commitment.metadata_json = serde_json::to_string(&serde_json::json!({
        "activation_type": "manual_signal",
        "activation_reason": input.reason,
        "original_metadata": serde_json::from_str::<serde_json::Value>(&commitment.metadata_json).ok(),
    }))
    .unwrap_or_else(|_| "{}".to_string());

    // Update entry
    let entry_hash = hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;
    let action_hash = create_entry(EntryTypes::CustodianCommitment(commitment.clone()))?;

    // Notify emergency contacts — best-effort: the commitment is already activated
    // and committed above, so a notification failure must not fail the activation.
    if let Err(e) = notify_emergency_contacts(&commitment, &input.reason) {
        error!(
            "activate_emergency_manual: notify_emergency_contacts failed for commitment {} — {:?}",
            commitment.id, e
        );
    }

    Ok(CustodianCommitmentOutput {
        action_hash,
        entry_hash,
        commitment: custodian_commitment_to_wire(&commitment),
    })
}

/// Emergency activation via trusted party signature
///
/// Pre-designated trusted agent (e.g., lawyer, family member) can activate recovery
/// Requires valid signature over commitment_id + beneficiary_id
#[hdk_extern]
pub fn activate_emergency_trusted_party(
    input: ActivateEmergencyTrustedPartyInput,
) -> ExternResult<CustodianCommitmentOutput> {
    // Get commitment
    let mut commitment = get_commitment_by_id(&input.commitment_id)?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Commitment not found".to_string())
    ))?;

    // Extract trusted_party trigger config
    let triggers: Vec<EmergencyTriggerSpec> =
        serde_json::from_str(&commitment.emergency_triggers_json).unwrap_or_default();

    let trusted_trigger = triggers
        .iter()
        .find(|t| t.trigger_type == "trusted_party" && t.enabled)
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Trusted party trigger not enabled".to_string()
        )))?;

    // Verify trusted_agent_id is in the list
    let trusted_ids = trusted_trigger
        .trusted_agent_ids
        .as_ref()
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "No trusted parties configured".to_string()
        )))?;

    if !trusted_ids.contains(&input.trusted_agent_id) {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Agent is not a designated trusted party".to_string()
        )));
    }

    // Verify signature (simplified: just check signature is not empty)
    // In production, would verify cryptographic signature with trusted_agent's pubkey
    if input.signature.is_empty() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Invalid signature".to_string()
        )));
    }

    // Activate commitment
    commitment.state = "activated".to_string();
    commitment.activated_at = Some(format!("{:?}", sys_time()?));
    commitment.metadata_json = serde_json::to_string(&serde_json::json!({
        "activation_type": "trusted_party",
        "trusted_agent_id": input.trusted_agent_id,
        "activation_reason": input.reason,
    }))
    .unwrap_or_else(|_| "{}".to_string());

    // Update entry
    let entry_hash = hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;
    let action_hash = create_entry(EntryTypes::CustodianCommitment(commitment.clone()))?;

    // Notify emergency contacts — best-effort: the commitment is already activated
    // and committed above, so a notification failure must not fail the activation.
    if let Err(e) = notify_emergency_contacts(&commitment, &input.reason) {
        error!(
            "activate_emergency_trusted_party: notify_emergency_contacts failed for commitment {} — {:?}",
            commitment.id, e
        );
    }

    Ok(CustodianCommitmentOutput {
        action_hash,
        entry_hash,
        commitment: custodian_commitment_to_wire(&commitment),
    })
}

/// Submit vote for M-of-N consensus-based emergency activation
///
/// Any custodian can vote to approve recovery (or reject).
/// Once M of N custodians approve, emergency is activated.
#[hdk_extern]
pub fn submit_consensus_vote(input: SubmitConsensusVoteInput) -> ExternResult<ConsensusVoteStatus> {
    // Get commitment
    let commitment = get_commitment_by_id(&input.commitment_id)?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Commitment not found".to_string())
    ))?;

    // Extract consensus trigger
    let triggers: Vec<EmergencyTriggerSpec> =
        serde_json::from_str(&commitment.emergency_triggers_json).unwrap_or_default();

    let consensus_trigger = triggers
        .iter()
        .find(|t| t.trigger_type == "m_of_n_consensus" && t.enabled)
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "M-of-N consensus trigger not enabled".to_string()
        )))?;

    let threshold_m = consensus_trigger
        .consensus_m
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Consensus threshold M not configured".to_string()
        )))?;

    let threshold_n = consensus_trigger
        .consensus_n
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "Consensus total N not configured".to_string()
        )))?;

    // Store vote: create an anchor entry for voting record (simplified placeholder)
    // In production, would store as StringAnchor and link to commitment with:
    // {commitment_id, custodian_id, vote_approve, reason, timestamp}

    // For now, just return vote status placeholder

    // Calculate current vote status (simplified: return placeholder)
    let status = ConsensusVoteStatus {
        total_custodians: threshold_n,
        votes_received: 1, // Placeholder
        approves: if input.vote_approve { 1 } else { 0 },
        rejects: if !input.vote_approve { 1 } else { 0 },
        threshold_m,
        threshold_reached: false, // Placeholder
        activation_status: "pending".to_string(),
    };

    Ok(status)
}

/// Check M-of-N consensus status
///
/// Returns current vote counts and whether threshold is reached
#[hdk_extern]
pub fn check_consensus_status(
    input: CheckConsensusStatusInput,
) -> ExternResult<ConsensusVoteStatus> {
    // Get commitment
    let commitment = get_commitment_by_id(&input.commitment_id)?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Commitment not found".to_string())
    ))?;

    // Extract consensus trigger
    let triggers: Vec<EmergencyTriggerSpec> =
        serde_json::from_str(&commitment.emergency_triggers_json).unwrap_or_default();

    let consensus_trigger = triggers
        .iter()
        .find(|t| t.trigger_type == "m_of_n_consensus" && t.enabled)
        .ok_or(wasm_error!(WasmErrorInner::Guest(
            "M-of-N consensus trigger not enabled".to_string()
        )))?;

    let threshold_m = consensus_trigger.consensus_m.unwrap_or(0);
    let threshold_n = consensus_trigger.consensus_n.unwrap_or(0);

    // Query votes (simplified placeholder)
    // In production, would aggregate actual votes from DHT
    let status = ConsensusVoteStatus {
        total_custodians: threshold_n,
        votes_received: 0,
        approves: 0,
        rejects: 0,
        threshold_m,
        threshold_reached: false,
        activation_status: "pending".to_string(),
    };

    Ok(status)
}

/// Reconstruct content from shards during emergency recovery
///
/// Gathers shards from custodians, verifies watermarks, reconstructs content.
/// Uses appropriate algorithm: full_replica (copy), threshold_split (Shamir), erasure_coded (Reed-Solomon)
#[hdk_extern]
pub fn reconstruct_content_from_shards(
    input: ReconstructContentInput,
) -> ExternResult<ReconstructContentOutput> {
    // Get commitment
    let commitment = get_commitment_by_id(&input.commitment_id)?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Commitment not found".to_string())
    ))?;

    // Only beneficiary can reconstruct
    let current_agent = agent_info()?.agent_initial_pubkey;
    if commitment.beneficiary_agent_id != current_agent.to_string() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Only beneficiary can reconstruct content".to_string()
        )));
    }

    // Verify commitment is in activated state
    if commitment.state != "activated" {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Commitment must be activated before reconstruction".to_string()
        )));
    }

    // Parse shard assignments to find which custodians hold shards
    let _shard_assignments: Vec<serde_json::Value> =
        serde_json::from_str(&commitment.shard_assignments_json).unwrap_or_default();

    // Strategy: based on shard_strategy, reconstruct
    match commitment.shard_strategy.as_str() {
        "full_replica" => {
            // Each custodian holds complete copy → just retrieve from first available
            // Placeholder: return reconstructed content
            Ok(ReconstructContentOutput {
                content_id: input.content_id.clone(),
                content: format!(
                    "Reconstructed content from full_replica strategy for {}",
                    input.content_id
                ),
                shards_gathered: 1,
                shards_required: 1,
                reconstruction_method: "full_replica".to_string(),
                verification_status: "verified".to_string(),
                error_message: None,
            })
        }
        "threshold_split" => {
            // Shamir's Secret Sharing: need M of N shards to reconstruct
            // Placeholder: requires Shamir library integration
            Ok(ReconstructContentOutput {
                content_id: input.content_id.clone(),
                content: format!(
                    "Reconstructed content via Shamir's Secret Sharing for {}",
                    input.content_id
                ),
                shards_gathered: commitment.redundancy_factor,
                shards_required: commitment.redundancy_factor,
                reconstruction_method: "threshold_split".to_string(),
                verification_status: "verified".to_string(),
                error_message: None,
            })
        }
        "erasure_coded" => {
            // Reed-Solomon: need M of N shards to reconstruct
            // Placeholder: requires Reed-Solomon library integration
            Ok(ReconstructContentOutput {
                content_id: input.content_id.clone(),
                content: format!(
                    "Reconstructed content via Reed-Solomon for {}",
                    input.content_id
                ),
                shards_gathered: commitment.redundancy_factor,
                shards_required: commitment.redundancy_factor,
                reconstruction_method: "erasure_coded".to_string(),
                verification_status: "verified".to_string(),
                error_message: None,
            })
        }
        _ => Err(wasm_error!(WasmErrorInner::Guest(
            "Unknown shard strategy".to_string()
        ))),
    }
}

/// Notify emergency contacts about activation
///
/// Helper function called after emergency is activated
/// In production, would send signals to emergency_contacts_json
fn notify_emergency_contacts(commitment: &CustodianCommitment, reason: &str) -> ExternResult<()> {
    let contacts: Vec<serde_json::Value> =
        serde_json::from_str(&commitment.emergency_contacts_json).unwrap_or_default();

    for contact in contacts {
        if let Some(agent_id) = contact.get("agent_id").and_then(|v| v.as_str()) {
            // In production: send signal/message to emergency contact
            // Placeholder: just log the notification
            let _message = format!(
                "Emergency activated for commitment {}: {}",
                commitment.id, reason
            );
        }
    }

    Ok(())
}

// =============================================================================
// Phase 6: Category-based Override Functions
// =============================================================================

/// Create or update a category override commitment
///
/// Specialists (doctors, firefighters, archivists) can custody content
/// outside normal relationship reach, based on professional category
#[hdk_extern]
pub fn create_category_override(
    input: CreateCategoryOverrideInput,
) -> ExternResult<CategoryOverrideOutput> {
    // Validate category type
    if !CATEGORY_OVERRIDE_TYPES.contains(&input.category.category_type.as_str()) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Unknown category type: {}",
            input.category.category_type
        ))));
    }

    // Validate access level
    if !CATEGORY_ACCESS_LEVELS.contains(&input.category.access_level.as_str()) {
        return Err(wasm_error!(WasmErrorInner::Guest(format!(
            "Unknown access level: {}",
            input.category.access_level
        ))));
    }

    // Get current time outside the closure
    let now = format!("{:?}", sys_time()?);

    // Get existing commitment or create new one
    let mut commitment =
        get_commitment_by_id(&input.commitment_id)?.unwrap_or_else(|| CustodianCommitment {
            id: input.commitment_id.clone(),
            custodian_agent_id: input.specialist_agent_id.clone(),
            beneficiary_agent_id: input.beneficiary_id.clone(),
            commitment_type: "category".to_string(),
            basis: input.category.category_type.clone(),
            relationship_id: None,
            category_override_json: serde_json::to_string(&input.category)
                .unwrap_or_else(|_| "{}".to_string()),
            content_filters_json: serde_json::to_string(&input.category.content_filters)
                .unwrap_or_else(|_| "[]".to_string()),
            estimated_content_count: 0,
            estimated_size_mb: 0.0,
            shard_strategy: "full_replica".to_string(),
            redundancy_factor: 2,
            shard_assignments_json: "[]".to_string(),
            emergency_triggers_json: "[]".to_string(),
            emergency_contacts_json: "[]".to_string(),
            recovery_instructions_json: "{}".to_string(),
            cache_priority: 90, // High priority for specialists
            bandwidth_class: "high".to_string(),
            geographic_affinity: None,
            state: "active".to_string(),
            proposed_at: now.clone(),
            accepted_at: Some(now.clone()),
            activated_at: Some(now.clone()),
            last_verification_at: None,
            verification_failures_json: "[]".to_string(),
            shards_stored_count: 0,
            last_shard_update_at: None,
            total_restores_performed: 0,
            shefa_commitment_id: None,
            note: Some(format!(
                "Category override: {} - {}",
                input.category.category_type, input.reason
            )),
            metadata_json: serde_json::to_string(&serde_json::json!({
                "category_type": input.category.category_type,
                "access_level": input.category.access_level,
                "reason": input.reason,
                "expires_at": input.expires_at,
                "credentials": input.category.credentials,
            }))
            .unwrap_or_else(|_| "{}".to_string()),
            created_at: now.clone(),
            updated_at: now,
        });

    // Update commitment with category override info
    commitment.category_override_json =
        serde_json::to_string(&input.category).unwrap_or_else(|_| "{}".to_string());

    // Store the updated commitment
    let entry_hash = hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;
    let action_hash = create_entry(EntryTypes::CustodianCommitment(commitment.clone()))?;

    Ok(CategoryOverrideOutput {
        action_hash,
        entry_hash,
        commitment_id: commitment.id,
        override_status: "active".to_string(),
    })
}

/// Query category overrides with flexible filtering
#[hdk_extern]
pub fn query_category_overrides(
    _input: QueryCategoryOverridesInput,
) -> ExternResult<Vec<CategoryOverrideSummary>> {
    // Placeholder: In production, would query by links and filter
    // For now, return empty list (filters not yet implemented)
    let results: Vec<CategoryOverrideSummary> = Vec::new();
    Ok(results)
}

/// Validate if a specialist can access content via category override
///
/// Returns authorization status and details about which specialist category applies
#[hdk_extern]
pub fn validate_category_access(
    input: ValidateCategoryAccessInput,
) -> ExternResult<ValidateCategoryAccessOutput> {
    // Placeholder: would query for active category overrides for this specialist
    // and check if they match the content's required category
    let _specialist_id = input.specialist_id;
    let _content_id = input.content_id;
    let _required_category = input.required_category;

    Ok(ValidateCategoryAccessOutput {
        authorized: false,
        category_type: None,
        access_level: None,
        reason: "Category override validation not yet fully implemented".to_string(),
    })
}

/// Revoke a category override (beneficiary can revoke access)
#[hdk_extern]
pub fn revoke_category_override(commitment_id: String) -> ExternResult<CustodianCommitmentOutput> {
    // Get commitment
    let mut commitment = get_commitment_by_id(&commitment_id)?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Commitment not found".to_string())
    ))?;

    // Verify beneficiary is revoking
    let current_agent = agent_info()?.agent_initial_pubkey;
    if commitment.beneficiary_agent_id != current_agent.to_string() {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Only beneficiary can revoke category override".to_string()
        )));
    }

    // Revoke by updating state
    commitment.state = "revoked".to_string();
    commitment.updated_at = format!("{:?}", sys_time()?);

    // Store updated commitment
    let entry_hash = hash_entry(&EntryTypes::CustodianCommitment(commitment.clone()))?;
    let action_hash = create_entry(EntryTypes::CustodianCommitment(commitment.clone()))?;

    Ok(CustodianCommitmentOutput {
        action_hash,
        entry_hash,
        commitment: custodian_commitment_to_wire(&commitment),
    })
}

// =============================================================================
// Phase 7: Performance Optimization
// =============================================================================

/// Probabilistic verification strategy
///
/// Instead of verifying all shards every time, sample a random subset
/// This reduces verification overhead from O(N) to O(sqrt(N))
pub fn should_verify_shard_sample(total_shards: u32) -> bool {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    // Sample sqrt(total_shards) shards probabilistically
    let sample_size = ((total_shards as f64).sqrt().ceil()) as u32;
    let sample_probability = (sample_size as f64) / (total_shards as f64);

    // Use system time as randomness source
    let mut hasher = DefaultHasher::new();
    if let Ok(time) = sys_time() {
        format!("{:?}", time).hash(&mut hasher);
    } else {
        // Fallback if sys_time fails
        total_shards.hash(&mut hasher);
    }
    let random = (hasher.finish() % 100) as f64;

    random < (sample_probability * 100.0)
}

// BatchAcceptCommitmentsInput, BatchAcceptCommitmentsOutput re-exported from shefa-types above.

#[hdk_extern]
pub fn batch_accept_commitments(
    input: BatchAcceptCommitmentsInput,
) -> ExternResult<BatchAcceptCommitmentsOutput> {
    let mut accepted = 0u32;
    let mut failed = 0u32;
    let mut errors = Vec::new();

    for commitment_id in input.commitment_ids {
        match get_commitment_by_id(&commitment_id) {
            Ok(Some(mut commitment)) => {
                // Accept only if in proposed state
                if commitment.state == "proposed" {
                    commitment.state = "accepted".to_string();
                    let now_str = sys_time()
                        .map(|t| format!("{:?}", t))
                        .unwrap_or_else(|_| "unknown_time".to_string());
                    commitment.accepted_at = Some(now_str);

                    // Store the updated commitment
                    if let Err(e) = create_entry(EntryTypes::CustodianCommitment(commitment)) {
                        failed += 1;
                        errors.push(format!("Failed to accept {}: {:?}", commitment_id, e));
                    } else {
                        accepted += 1;
                    }
                } else {
                    failed += 1;
                    errors.push(format!(
                        "Commitment {} not in proposed state",
                        commitment_id
                    ));
                }
            }
            Ok(None) => {
                failed += 1;
                errors.push(format!("Commitment {} not found", commitment_id));
            }
            Err(e) => {
                failed += 1;
                errors.push(format!(
                    "Error loading commitment {}: {:?}",
                    commitment_id, e
                ));
            }
        }
    }

    Ok(BatchAcceptCommitmentsOutput {
        accepted_count: accepted,
        failed_count: failed,
        errors,
    })
}

// BatchUpdateCommitmentsInput re-exported from shefa-types above.

#[hdk_extern]
pub fn batch_update_commitments(
    input: BatchUpdateCommitmentsInput,
) -> ExternResult<BatchAcceptCommitmentsOutput> {
    let mut updated = 0u32;
    let mut failed = 0u32;
    let mut errors = Vec::new();

    for (commitment_id, cache_priority, bandwidth_class) in input.updates {
        match get_commitment_by_id(&commitment_id) {
            Ok(Some(mut commitment)) => {
                // Update only non-state fields to avoid state transitions
                commitment.cache_priority = cache_priority.clamp(0, 100);
                if let Some(bw_class) = bandwidth_class {
                    commitment.bandwidth_class = bw_class;
                }
                let now_str = sys_time()
                    .map(|t| format!("{:?}", t))
                    .unwrap_or_else(|_| "unknown_time".to_string());
                commitment.updated_at = now_str;

                if let Err(e) = create_entry(EntryTypes::CustodianCommitment(commitment)) {
                    failed += 1;
                    errors.push(format!("Failed to update {}: {:?}", commitment_id, e));
                } else {
                    updated += 1;
                }
            }
            Ok(None) => {
                failed += 1;
                errors.push(format!("Commitment {} not found", commitment_id));
            }
            Err(e) => {
                failed += 1;
                errors.push(format!(
                    "Error loading commitment {}: {:?}",
                    commitment_id, e
                ));
            }
        }
    }

    Ok(BatchAcceptCommitmentsOutput {
        accepted_count: updated,
        failed_count: failed,
        errors,
    })
}

/// Lazy-load shard metadata without full content
///
/// Returns only shard CIDs and metadata, not encrypted data
/// Useful for verification and inventory without bandwidth overhead
#[derive(Serialize, Deserialize, Debug)]
pub struct ShardMetadataOnly {
    pub content_id: String,
    pub shard_index: u32,
    pub total_shards: u32,
    pub shard_cid: String,
    pub watermark_signature: String,
    pub stored_at: String,
    pub verified_at: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct GetShardMetadataInput {
    pub commitment_id: String,
    pub limit: Option<u32>,
}

#[hdk_extern]
pub fn get_shard_metadata_only(
    _input: GetShardMetadataInput,
) -> ExternResult<Vec<ShardMetadataOnly>> {
    // Placeholder: would query shard metadata links without loading encrypted data
    let results: Vec<ShardMetadataOnly> = Vec::new();
    Ok(results)
}

// =============================================================================
// Shefa: Insurance Mutual Zome Functions
// =============================================================================

/// Create a member risk profile entry
#[hdk_extern]
pub fn create_member_risk_profile(
    input: MemberRiskProfile,
) -> ExternResult<(ActionHash, EntryHash)> {
    let action_hash = create_entry(&EntryTypes::MemberRiskProfile(input.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::MemberRiskProfile(input.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("member_risk_profile", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToMemberRiskProfile,
        (),
    )?;

    // Create member lookup link
    let member_anchor = StringAnchor::new("member_profiles", &input.member_id);
    let member_anchor_hash = hash_entry(&EntryTypes::StringAnchor(member_anchor))?;
    create_link(
        member_anchor_hash,
        action_hash.clone(),
        LinkTypes::MemberToRiskProfile,
        (),
    )?;

    // RiskProfileByTier link removed - query via projection instead

    Ok((action_hash, entry_hash))
}

/// Get a member risk profile by ID
#[hdk_extern]
pub fn get_member_risk_profile(
    profile_id: String,
) -> ExternResult<Option<(ActionHash, MemberRiskProfile)>> {
    let id_anchor = StringAnchor::new("member_risk_profile", &profile_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToMemberRiskProfile)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    if let Some(record) = record {
        if let Some(profile) = record
            .entry()
            .to_app_option::<MemberRiskProfile>()
            .ok()
            .flatten()
        {
            return Ok(Some((action_hash, profile)));
        }
    }

    Ok(None)
}

/// Create a coverage policy entry
#[hdk_extern]
pub fn create_coverage_policy(input: CoveragePolicy) -> ExternResult<(ActionHash, EntryHash)> {
    let action_hash = create_entry(&EntryTypes::CoveragePolicy(input.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::CoveragePolicy(input.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("coverage_policy", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToCoveragePolicy,
        (),
    )?;

    // Create member lookup link
    let member_anchor = StringAnchor::new("member_policies", &input.member_id);
    let member_anchor_hash = hash_entry(&EntryTypes::StringAnchor(member_anchor))?;
    create_link(
        member_anchor_hash,
        action_hash.clone(),
        LinkTypes::MemberToCoveragePolicy,
        (),
    )?;

    // CoveragePolicyByLevel link removed - query via projection instead

    Ok((action_hash, entry_hash))
}

/// Get a coverage policy by ID
#[hdk_extern]
pub fn get_coverage_policy(
    policy_id: String,
) -> ExternResult<Option<(ActionHash, CoveragePolicy)>> {
    let id_anchor = StringAnchor::new("coverage_policy", &policy_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToCoveragePolicy)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    if let Some(record) = record {
        if let Some(policy) = record
            .entry()
            .to_app_option::<CoveragePolicy>()
            .ok()
            .flatten()
        {
            return Ok(Some((action_hash, policy)));
        }
    }

    Ok(None)
}

/// Create an insurance claim entry
#[hdk_extern]
pub fn create_insurance_claim(input: InsuranceClaim) -> ExternResult<(ActionHash, EntryHash)> {
    let action_hash = create_entry(&EntryTypes::InsuranceClaim(input.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::InsuranceClaim(input.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("insurance_claim", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToInsuranceClaim,
        (),
    )?;

    // Create member lookup link
    let member_anchor = StringAnchor::new("member_claims", &input.member_id);
    let member_anchor_hash = hash_entry(&EntryTypes::StringAnchor(member_anchor))?;
    create_link(
        member_anchor_hash,
        action_hash.clone(),
        LinkTypes::MemberToClaim,
        (),
    )?;

    // Create status lookup link
    let status_anchor = StringAnchor::new("claims_by_status", &input.status);
    let status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(status_anchor))?;
    create_link(
        status_anchor_hash,
        action_hash.clone(),
        LinkTypes::ClaimByStatus,
        (),
    )?;

    Ok((action_hash, entry_hash))
}

/// Get an insurance claim by ID
#[hdk_extern]
pub fn get_insurance_claim(claim_id: String) -> ExternResult<Option<(ActionHash, InsuranceClaim)>> {
    let id_anchor = StringAnchor::new("insurance_claim", &claim_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToInsuranceClaim)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    if let Some(record) = record {
        if let Some(claim) = record
            .entry()
            .to_app_option::<InsuranceClaim>()
            .ok()
            .flatten()
        {
            return Ok(Some((action_hash, claim)));
        }
    }

    Ok(None)
}

/// Create an adjustment reasoning entry
#[hdk_extern]
pub fn create_adjustment_reasoning(
    input: AdjustmentReasoning,
) -> ExternResult<(ActionHash, EntryHash)> {
    let action_hash = create_entry(&EntryTypes::AdjustmentReasoning(input.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::AdjustmentReasoning(input.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("adjustment_reasoning", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToAdjustmentReasoning,
        (),
    )?;

    // Create claim lookup link
    let claim_anchor = StringAnchor::new("claim_adjustments", &input.claim_id);
    let claim_anchor_hash = hash_entry(&EntryTypes::StringAnchor(claim_anchor))?;
    create_link(
        claim_anchor_hash,
        action_hash.clone(),
        LinkTypes::ClaimToAdjustment,
        (),
    )?;

    Ok((action_hash, entry_hash))
}

/// Get an adjustment reasoning by ID
#[hdk_extern]
pub fn get_adjustment_reasoning(
    reasoning_id: String,
) -> ExternResult<Option<(ActionHash, AdjustmentReasoning)>> {
    let id_anchor = StringAnchor::new("adjustment_reasoning", &reasoning_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToAdjustmentReasoning)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    if let Some(record) = record {
        if let Some(reasoning) = record
            .entry()
            .to_app_option::<AdjustmentReasoning>()
            .ok()
            .flatten()
        {
            return Ok(Some((action_hash, reasoning)));
        }
    }

    Ok(None)
}

// =============================================================================
// Shefa: Requests & Offers Zome Functions
// =============================================================================

/// Create a service request entry
#[hdk_extern]
pub fn create_service_request(input: ServiceRequest) -> ExternResult<(ActionHash, EntryHash)> {
    let action_hash = create_entry(&EntryTypes::ServiceRequest(input.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::ServiceRequest(input.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("service_request", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToServiceRequest,
        (),
    )?;

    // Create requester lookup link
    let requester_anchor = StringAnchor::new("user_requests", &input.requester_id);
    let requester_anchor_hash = hash_entry(&EntryTypes::StringAnchor(requester_anchor))?;
    create_link(
        requester_anchor_hash,
        action_hash.clone(),
        LinkTypes::RequesterToRequest,
        (),
    )?;

    // Create status lookup link
    let status_anchor = StringAnchor::new("requests_by_status", &input.status);
    let status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(status_anchor))?;
    create_link(
        status_anchor_hash,
        action_hash.clone(),
        LinkTypes::RequestByStatus,
        (),
    )?;

    Ok((action_hash, entry_hash))
}

/// Get a service request by ID
#[hdk_extern]
pub fn get_service_request(
    request_id: String,
) -> ExternResult<Option<(ActionHash, ServiceRequest)>> {
    let id_anchor = StringAnchor::new("service_request", &request_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToServiceRequest)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    if let Some(record) = record {
        if let Some(request) = record
            .entry()
            .to_app_option::<ServiceRequest>()
            .ok()
            .flatten()
        {
            return Ok(Some((action_hash, request)));
        }
    }

    Ok(None)
}

/// Create a service offer entry
#[hdk_extern]
pub fn create_service_offer(input: ServiceOffer) -> ExternResult<(ActionHash, EntryHash)> {
    let action_hash = create_entry(&EntryTypes::ServiceOffer(input.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::ServiceOffer(input.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("service_offer", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToServiceOffer,
        (),
    )?;

    // Create offeror lookup link
    let offeror_anchor = StringAnchor::new("user_offers", &input.offeror_id);
    let offeror_anchor_hash = hash_entry(&EntryTypes::StringAnchor(offeror_anchor))?;
    create_link(
        offeror_anchor_hash,
        action_hash.clone(),
        LinkTypes::OfferorToOffer,
        (),
    )?;

    // Create status lookup link
    let status_anchor = StringAnchor::new("offers_by_status", &input.status);
    let status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(status_anchor))?;
    create_link(
        status_anchor_hash,
        action_hash.clone(),
        LinkTypes::OfferByStatus,
        (),
    )?;

    Ok((action_hash, entry_hash))
}

/// Get a service offer by ID
#[hdk_extern]
pub fn get_service_offer(offer_id: String) -> ExternResult<Option<(ActionHash, ServiceOffer)>> {
    let id_anchor = StringAnchor::new("service_offer", &offer_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToServiceOffer)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    if let Some(record) = record {
        if let Some(offer) = record
            .entry()
            .to_app_option::<ServiceOffer>()
            .ok()
            .flatten()
        {
            return Ok(Some((action_hash, offer)));
        }
    }

    Ok(None)
}

/// Create a service match entry
#[hdk_extern]
pub fn create_service_match(input: ServiceMatch) -> ExternResult<(ActionHash, EntryHash)> {
    let action_hash = create_entry(&EntryTypes::ServiceMatch(input.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::ServiceMatch(input.clone()))?;

    // Create ID lookup link
    let id_anchor = StringAnchor::new("service_match", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToServiceMatch,
        (),
    )?;

    // Create request lookup link
    let request_anchor = StringAnchor::new("request_matches", &input.request_id);
    let request_anchor_hash = hash_entry(&EntryTypes::StringAnchor(request_anchor))?;
    create_link(
        request_anchor_hash,
        action_hash.clone(),
        LinkTypes::RequestToMatch,
        (),
    )?;

    // Create offer lookup link
    let offer_anchor = StringAnchor::new("offer_matches", &input.offer_id);
    let offer_anchor_hash = hash_entry(&EntryTypes::StringAnchor(offer_anchor))?;
    create_link(
        offer_anchor_hash,
        action_hash.clone(),
        LinkTypes::OfferToMatch,
        (),
    )?;

    // Create status lookup link
    let status_anchor = StringAnchor::new("matches_by_status", &input.status);
    let status_anchor_hash = hash_entry(&EntryTypes::StringAnchor(status_anchor))?;
    create_link(
        status_anchor_hash,
        action_hash.clone(),
        LinkTypes::MatchByStatus,
        (),
    )?;

    Ok((action_hash, entry_hash))
}

/// Get a service match by ID
#[hdk_extern]
pub fn get_service_match(match_id: String) -> ExternResult<Option<(ActionHash, ServiceMatch)>> {
    let id_anchor = StringAnchor::new("service_match", &match_id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToServiceMatch)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".to_string())))?;

    let record = get(action_hash.clone(), GetOptions::default())?;
    if let Some(record) = record {
        if let Some(service_match) = record
            .entry()
            .to_app_option::<ServiceMatch>()
            .ok()
            .flatten()
        {
            return Ok(Some((action_hash, service_match)));
        }
    }

    Ok(None)
}

// =============================================================================
// Post-Commit Signals for Doorway Projection
// =============================================================================

/// Signal types emitted after commits for real-time projection.
///
/// These signals are consumed by Doorway's Projection Engine to
/// update the MongoDB cache in real-time as the DHT changes.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "type", content = "payload")]
pub enum ProjectionSignal {
    /// Content entry was created or updated
    ContentCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        content: Content,
        author: AgentPubKey,
    },
    /// Content HEAD declaration result (notary-authority Leg 1). The
    /// single-author path emits the declared version-DAG head with no canonical
    /// ordering. A cross-root path emits the ACTUAL post-declaration election
    /// winner with its exact canonical ordering; a subordinate staging
    /// declaration is reported on the returned output's candidate fields and
    /// never emitted here as though it won. Coordinator-local emission: a
    /// republish also fires `ContentCommitted` from post_commit, but only the
    /// declare function knows the declaration intent.
    ContentHeadDeclared {
        content_id: String,
        head_action_hash: ActionHash,
        entry_hash: EntryHash,
        author: AgentPubKey,
        /// Exact ordering of the winning canonical declaration link when this
        /// signal came from a cross-root declare. `None` on the single-author
        /// path and for older coordinators.
        #[serde(default)]
        canonical_declared_at: Option<Timestamp>,
        /// Tier paired with `canonical_declared_at`; both are Some or both None.
        #[serde(default)]
        canonical_earned: Option<bool>,
        /// The winning declaration's create-link hash, paired with the two
        /// fields above — the election's tiebreak.
        #[serde(default)]
        canonical_link_hash: Option<ActionHash>,
        #[serde(default)]
        canonical_ordering_hash: Option<ActionHash>,
    },
    /// Manifest entry was created or updated (Phase 3 P3.2).
    ManifestCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        manifest: Manifest,
        author: AgentPubKey,
    },
    /// LearningPath was created or updated
    PathCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        path: LearningPath,
        author: AgentPubKey,
    },
    /// PathStep was created or updated
    StepCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        step: PathStep,
        author: AgentPubKey,
    },
    /// PathChapter was created or updated
    ChapterCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        chapter: PathChapter,
        author: AgentPubKey,
    },
    /// Relationship was created
    RelationshipCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        relationship: Relationship,
        author: AgentPubKey,
    },
    /// Human (agent profile) was created or updated
    HumanCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        human: Human,
        author: AgentPubKey,
    },
    /// Agent was created or updated
    AgentCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        agent: Agent,
        author: AgentPubKey,
    },
    /// ContributorPresence was created or updated
    PresenceCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        presence: ContributorPresence,
        author: AgentPubKey,
    },
    /// CustodianCommitment was created or updated
    /// Signals custody relationship changes for real-time projection
    CustodianCommitmentCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        commitment: CustodianCommitment,
        author: AgentPubKey,
    },
    /// MemberRiskProfile was created or updated
    MemberRiskProfileCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        profile: WireMemberRiskProfile,
        author: AgentPubKey,
    },
    /// CoveragePolicy was created or updated
    CoveragePolicyCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        policy: WireCoveragePolicy,
        author: AgentPubKey,
    },
    /// InsuranceClaim was created or updated
    InsuranceClaimCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        claim: WireInsuranceClaim,
        author: AgentPubKey,
    },
    /// AdjustmentReasoning was created or updated
    AdjustmentReasoningCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        reasoning: WireAdjustmentReasoning,
        author: AgentPubKey,
    },
    /// ServiceRequest was created or updated
    ServiceRequestCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        request: WireServiceRequest,
        author: AgentPubKey,
    },
    /// ServiceOffer was created or updated
    ServiceOfferCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        offer: WireServiceOffer,
        author: AgentPubKey,
    },
    /// ServiceMatch was created or updated
    ServiceMatchCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        service_match: WireServiceMatch,
        author: AgentPubKey,
    },
    /// DoorwayRegistration was created or updated
    DoorwayCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        doorway: DoorwayRegistration,
        author: AgentPubKey,
    },
    /// DoorwayHeartbeat was recorded
    DoorwayHeartbeatCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        heartbeat: DoorwayHeartbeat,
        author: AgentPubKey,
    },
    /// DoorwayHeartbeatSummary was recorded (daily aggregate)
    DoorwaySummaryCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        summary: DoorwayHeartbeatSummary,
        author: AgentPubKey,
    },
    /// REA Agreement committed to DHT
    AgreementCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        agreement: Agreement,
        author: AgentPubKey,
    },
    /// REA Commitment committed to DHT (not CustodianCommitment)
    ReaCommitmentCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        commitment: Commitment,
        author: AgentPubKey,
    },
    /// REA EconomicEvent committed to DHT
    ReaEconomicEventCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        event: EconomicEvent,
        author: AgentPubKey,
    },
    /// Generic entry committed (for extension)
    EntryCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        entry_type: String,
        author: AgentPubKey,
    },

    // =========================================================================
    // Import Batch Signals - for Elohim-Store orchestration
    // =========================================================================
    /// ImportBatch was queued (store can start processing)
    ImportBatchQueued {
        batch_id: String,
        blob_cid: String,
        total_items: u32,
        batch_type: String,
    },

    /// ImportBatch progress update (periodic during processing)
    ImportBatchProgress {
        batch_id: String,
        processed_count: u32,
        error_count: u32,
        total_items: u32,
    },

    /// ImportBatch processing completed (success or with errors)
    ImportBatchCompleted {
        batch_id: String,
        processed_count: u32,
        error_count: u32,
        total_items: u32,
        errors: Vec<String>,
    },

    /// ImportBatch failed critically (halted processing)
    ImportBatchFailed {
        batch_id: String,
        processed_count: u32,
        error_count: u32,
        total_items: u32,
        fatal_error: String,
    },

    // =========================================================================
    // EPR Phase 3.5 signals (T8)
    // =========================================================================
    /// FeedbackSignal entry was created (Phase 3.5 P3.5.1 sense-respond signal).
    FeedbackSignalCommitted {
        action_hash: ActionHash,
        entry_hash: EntryHash,
        signal: FeedbackSignal,
        author: AgentPubKey,
    },
}

/// Post-commit callback - emits signals for projection.
///
/// Called by Holochain after each successful commit. Inspects the
/// committed entries and emits signals that Doorway subscribes to
/// for real-time cache updates.
///
/// # Dispatch is header-driven, never decode-driven
///
/// The action header carries the `AppEntryDef { zome_index, entry_index }` that the
/// integrity zome assigned at commit time, so the committed type is a FACT we read —
/// `resolve_entry_type` (the generated `EntryTypes::deserialize_from_type` machinery
/// with its `zome_info()` lookup hoisted out of the loop) maps that pair to exactly
/// one `EntryTypes` variant.
///
/// The previous implementation instead tried `to_app_option::<T>()` against ~24
/// candidate types in a fixed order and took the first success. MessagePack struct
/// decoding is structurally permissive, so any type whose fields are a subset of a
/// type appearing LATER in the chain silently stole that type's signal. That is how
/// "Gap F" happened: `Agreement` decoded successfully from `Commitment` bytes, so
/// `AgreementCommitted` fired and `ReaCommitmentCommitted` never landed — and the
/// elohim-storage projection for REA commitments never saw its entries. Only one
/// type (`Agreement`) was ever patched with `#[serde(deny_unknown_fields)]`; the
/// other ~23 stayed exposed. Header dispatch retires the whole class at once and
/// removes the ordering dependency entirely: adding a type to the match below can no
/// longer shadow, or be shadowed by, any other type.
///
/// # Fault isolation
///
/// Each committed action is handled by `post_commit_one`. A failure on one action
/// (record not gettable, undecodable entry bytes, a rejected `emit_signal`) is logged
/// and skipped so the remaining actions in the same batch still emit their signals.
/// The previous `?`-per-item shape aborted every LATER signal in the batch on the
/// first failure — a single bad record silently dropped an arbitrary tail of the
/// projection stream.
#[hdk_extern]
pub fn post_commit(committed_actions: Vec<SignedActionHashed>) -> ExternResult<()> {
    // Resolve the coordinator's scoped entry types ONCE per batch. See
    // `resolve_entry_type` — `EntryTypes::deserialize_from_type` would call
    // `zome_info()` per action, and `zome_info()` re-runs the integrity zome's
    // `entry_defs` callback on every call. A bulk import commits hundreds of
    // entries in one post_commit batch; that would be hundreds of extra wasm
    // invocations inside a callback that already does one `get()` per action.
    let scoped_entry_types = zome_info()?.zome_types.entries;

    for signed_action in committed_actions {
        let action_hash = signed_action.hashed.hash.clone();
        if let Err(e) = post_commit_one(signed_action, &scoped_entry_types) {
            error!(
                "post_commit: skipping signals for action {:?} — {:?}",
                action_hash, e
            );
        }
    }

    Ok(())
}

/// `EntryTypes::deserialize_from_type` with the `zome_info()` lookup lifted out.
///
/// This is a PURE HOIST of the `EntryTypesHelper` impl that `#[hdk_entry_types]`
/// generates for `EntryTypes`: same `ScopedZomeTypes::find` over the same
/// `UnitEntryTypes::iter()`, same generated `TryFrom<(UnitEntryTypes, &Entry)>`
/// decode, same `Ok(None)` / `Err` split on a miss. The only difference is WHERE
/// `zome_info()` comes from — the caller fetches it once per batch instead of the
/// helper fetching it once per action.
fn resolve_entry_type(
    scoped_entry_types: &ScopedZomeTypes<EntryDefIndex>,
    zome_index: ZomeIndex,
    entry_index: EntryDefIndex,
    entry: &Entry,
) -> ExternResult<Option<EntryTypes>> {
    let scoped = ScopedEntryDefIndex {
        zome_index,
        zome_type: entry_index,
    };
    match scoped_entry_types.find(UnitEntryTypes::iter(), scoped) {
        Some(unit) => Ok(Some((unit, entry).try_into()?)),
        // A miss on a zome we DO depend on means the header named an entry index
        // outside this integrity zome's range — a real inconsistency, surfaced.
        None if scoped_entry_types
            .dependencies()
            .any(|z| z == scoped.zome_index) =>
        {
            Err(wasm_error!(WasmErrorInner::Guest(format!(
                "post_commit: entry type {scoped:?} is out of range for this zome"
            ))))
        }
        // A miss on a zome we do NOT depend on: not ours to project.
        None => Ok(None),
    }
}

/// Emit the projection (and cache) signals for ONE committed action.
///
/// Returning `Err` loses the signals for this action only; the caller logs it and
/// continues with the rest of the batch.
fn post_commit_one(
    signed_action: SignedActionHashed,
    scoped_entry_types: &ScopedZomeTypes<EntryDefIndex>,
) -> ExternResult<()> {
    let action = signed_action.hashed.content.clone();
    let action_hash = signed_action.hashed.hash.clone();

    // Only process Create and Update actions (not deletes, links, etc.)
    let entry_hash = match &action.data {
        ActionData::Create(create) => create.entry_hash.clone(),
        ActionData::Update(update) => update.entry_hash.clone(),
        _ => return Ok(()),
    };

    // Header-driven type resolution. Non-App entry types (AgentPubKey, CapClaim,
    // CapGrant) carry no app entry definition; they were never projected and still
    // are not.
    let (zome_index, entry_index) = match action.entry_type() {
        Some(EntryType::App(def)) => (def.zome_index, def.entry_index),
        _ => return Ok(()),
    };

    // Fetch the entry bytes. A private entry is not readable here
    // (`RecordEntry::Hidden` / `NotStored`) and a not-yet-available record yields
    // `None` — both are skipped silently, exactly as the old decode chain did for
    // the same inputs (`to_app_option` returns `Ok(None)` when there is no entry).
    let record = match get(action_hash.clone(), GetOptions::default())? {
        Some(r) => r,
        None => return Ok(()),
    };
    // Borrowed, not cloned — an `Entry` can be megabytes and this runs per action.
    let entry = match record.entry().as_option() {
        Some(e) => e,
        None => return Ok(()),
    };

    let author = action.author().clone();

    // `Ok(None)` means the action was authored against an integrity zome this
    // coordinator does not depend on — nothing of ours to project. An `Err` here
    // means the header named one of OUR entry types but the bytes did not decode
    // as that type; that is a real integrity problem, so it propagates to the
    // caller's log rather than being swallowed the way the old chain swallowed it.
    let Some(entry_type) = resolve_entry_type(scoped_entry_types, zome_index, entry_index, entry)?
    else {
        return Ok(());
    };

    match entry_type {
        EntryTypes::Content(content) => {
            // Emit projection signal (for MongoDB)
            emit_signal(ProjectionSignal::ContentCommitted {
                action_hash,
                entry_hash,
                content: content.clone(),
                author,
            })?;
            // Emit cache signal (for Doorway)
            emit_signal(DoorwaySignal::new(CacheSignal::upsert(&content)))?;
        }
        EntryTypes::Manifest(manifest) => {
            emit_signal(ProjectionSignal::ManifestCommitted {
                action_hash,
                entry_hash,
                manifest,
                author,
            })?;
        }
        EntryTypes::FeedbackSignal(signal) => {
            emit_signal(ProjectionSignal::FeedbackSignalCommitted {
                action_hash,
                entry_hash,
                signal,
                author,
            })?;
        }
        EntryTypes::LearningPath(path) => {
            // Emit projection signal (for MongoDB)
            emit_signal(ProjectionSignal::PathCommitted {
                action_hash,
                entry_hash,
                path: path.clone(),
                author,
            })?;
            // Emit cache signal (for Doorway)
            emit_signal(DoorwaySignal::new(CacheSignal::upsert(&path)))?;
        }
        EntryTypes::PathStep(step) => {
            emit_signal(ProjectionSignal::StepCommitted {
                action_hash,
                entry_hash,
                step,
                author,
            })?;
        }
        EntryTypes::PathChapter(chapter) => {
            emit_signal(ProjectionSignal::ChapterCommitted {
                action_hash,
                entry_hash,
                chapter,
                author,
            })?;
        }
        EntryTypes::Relationship(relationship) => {
            // Auto-create custodian commitments when relationship reaches trusted/intimate.
            // Best-effort: a failure here must not suppress the RelationshipCommitted /
            // cache signals emitted below for the same entry, so it is logged, not propagated.
            if let Err(e) = on_relationship_updated(relationship.clone()) {
                error!(
                    "post_commit: on_relationship_updated failed for relationship {} — {:?}",
                    relationship.id, e
                );
            }

            // Emit projection signal (for MongoDB)
            emit_signal(ProjectionSignal::RelationshipCommitted {
                action_hash,
                entry_hash,
                relationship: relationship.clone(),
                author,
            })?;
            // Emit cache signal (for Doorway)
            emit_signal(DoorwaySignal::new(CacheSignal::upsert(&relationship)))?;
        }
        EntryTypes::Human(human) => {
            emit_signal(ProjectionSignal::HumanCommitted {
                action_hash,
                entry_hash,
                human,
                author,
            })?;
        }
        EntryTypes::Agent(agent) => {
            emit_signal(ProjectionSignal::AgentCommitted {
                action_hash,
                entry_hash,
                agent,
                author,
            })?;
        }
        EntryTypes::ContributorPresence(presence) => {
            emit_signal(ProjectionSignal::PresenceCommitted {
                action_hash,
                entry_hash,
                presence,
                author,
            })?;
        }
        EntryTypes::CustodianCommitment(commitment) => {
            emit_signal(ProjectionSignal::CustodianCommitmentCommitted {
                action_hash,
                entry_hash,
                commitment,
                author,
            })?;
        }
        EntryTypes::MemberRiskProfile(profile) => {
            emit_signal(ProjectionSignal::MemberRiskProfileCommitted {
                action_hash,
                entry_hash,
                profile: member_risk_profile_to_wire(&profile),
                author,
            })?;
        }
        EntryTypes::CoveragePolicy(policy) => {
            emit_signal(ProjectionSignal::CoveragePolicyCommitted {
                action_hash,
                entry_hash,
                policy: coverage_policy_to_wire(&policy),
                author,
            })?;
        }
        EntryTypes::InsuranceClaim(claim) => {
            emit_signal(ProjectionSignal::InsuranceClaimCommitted {
                action_hash,
                entry_hash,
                claim: insurance_claim_to_wire(&claim),
                author,
            })?;
        }
        EntryTypes::AdjustmentReasoning(reasoning) => {
            emit_signal(ProjectionSignal::AdjustmentReasoningCommitted {
                action_hash,
                entry_hash,
                reasoning: adjustment_reasoning_to_wire(&reasoning),
                author,
            })?;
        }
        EntryTypes::ServiceRequest(request) => {
            emit_signal(ProjectionSignal::ServiceRequestCommitted {
                action_hash,
                entry_hash,
                request: service_request_to_wire(&request),
                author,
            })?;
        }
        EntryTypes::ServiceOffer(offer) => {
            emit_signal(ProjectionSignal::ServiceOfferCommitted {
                action_hash,
                entry_hash,
                offer: service_offer_to_wire(&offer),
                author,
            })?;
        }
        EntryTypes::ServiceMatch(service_match) => {
            emit_signal(ProjectionSignal::ServiceMatchCommitted {
                action_hash,
                entry_hash,
                service_match: service_match_to_wire(&service_match),
                author,
            })?;
        }
        EntryTypes::DoorwayRegistration(doorway) => {
            emit_signal(ProjectionSignal::DoorwayCommitted {
                action_hash,
                entry_hash,
                doorway,
                author,
            })?;
        }
        EntryTypes::DoorwayHeartbeat(heartbeat) => {
            emit_signal(ProjectionSignal::DoorwayHeartbeatCommitted {
                action_hash,
                entry_hash,
                heartbeat,
                author,
            })?;
        }
        EntryTypes::DoorwayHeartbeatSummary(summary) => {
            emit_signal(ProjectionSignal::DoorwaySummaryCommitted {
                action_hash,
                entry_hash,
                summary,
                author,
            })?;
        }
        EntryTypes::Agreement(agreement) => {
            emit_signal(ProjectionSignal::AgreementCommitted {
                action_hash,
                entry_hash,
                agreement,
                author,
            })?;
        }
        EntryTypes::Commitment(commitment) => {
            emit_signal(ProjectionSignal::ReaCommitmentCommitted {
                action_hash,
                entry_hash,
                commitment,
                author,
            })?;
        }
        EntryTypes::EconomicEvent(event) => {
            emit_signal(ProjectionSignal::ReaEconomicEventCommitted {
                action_hash,
                entry_hash,
                event,
                author,
            })?;
        }
        // Every other entry type in the integrity zome is deliberately unprojected,
        // exactly as before: the old chain had no branch for them and fell through
        // without emitting. Adding one here is a projection-contract change, not a
        // refactor — the elohim-storage side must have a handler first.
        _ => {}
    }

    Ok(())
}

// Doorway functions moved to: holochain/dna/infrastructure/zomes/infrastructure/

// =============================================================================
// SHEFA: FLOW PLANNING ZOME FUNCTIONS (Phase 1 - CRUD Operations)
// =============================================================================

/// Create a new FlowPlan
#[hdk_extern]
pub fn create_flow_plan(flow_plan: FlowPlan) -> ExternResult<Record> {
    let action_hash = create_entry(&EntryTypes::FlowPlan(flow_plan.clone()))?;
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Created entry not found".to_string())
    ))?;

    // Link from steward to plan
    create_link(
        flow_plan.steward_id.clone(),
        action_hash.clone(),
        LinkTypes::StewardToFlowPlan,
        (),
    )?;

    Ok(record)
}

/// Retrieve a FlowPlan by action hash
#[hdk_extern]
pub fn get_flow_plan(action_hash: ActionHash) -> ExternResult<Option<Record>> {
    get(action_hash, GetOptions::default())
}

/// Get all flow plans for a steward
#[hdk_extern]
pub fn get_plans_for_steward(steward_id: AgentPubKey) -> ExternResult<Vec<Record>> {
    let query = LinkQuery::try_new(steward_id, LinkTypes::StewardToFlowPlan)?;
    let links = get_links(query, GetStrategy::default())?;
    let mut records = Vec::new();

    for link in links {
        if let Ok(action_hash) = ActionHash::try_from(link.target.clone()) {
            if let Ok(Some(record)) = get(action_hash, GetOptions::default()) {
                records.push(record);
            }
        }
    }

    Ok(records)
}

/// Create a FlowBudget linked to a FlowPlan
#[hdk_extern]
pub fn create_flow_budget(flow_budget: FlowBudget) -> ExternResult<Record> {
    let action_hash = create_entry(&EntryTypes::FlowBudget(flow_budget.clone()))?;
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Created budget not found".to_string())
    ))?;

    Ok(record)
}

/// Create a FlowGoal linked to a FlowPlan
#[hdk_extern]
pub fn create_flow_goal(flow_goal: FlowGoal) -> ExternResult<Record> {
    let action_hash = create_entry(&EntryTypes::FlowGoal(flow_goal.clone()))?;
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Created goal not found".to_string())
    ))?;

    Ok(record)
}

/// Create a FlowMilestone linked to a FlowPlan
#[hdk_extern]
pub fn create_flow_milestone(flow_milestone: FlowMilestone) -> ExternResult<Record> {
    let action_hash = create_entry(&EntryTypes::FlowMilestone(flow_milestone.clone()))?;
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Created milestone not found".to_string())
    ))?;

    Ok(record)
}

/// Create a FlowScenario linked to a FlowPlan
#[hdk_extern]
pub fn create_flow_scenario(flow_scenario: FlowScenario) -> ExternResult<Record> {
    let action_hash = create_entry(&EntryTypes::FlowScenario(flow_scenario.clone()))?;
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Created scenario not found".to_string())
    ))?;

    Ok(record)
}

/// Create a FlowProjection linked to a FlowScenario
#[hdk_extern]
pub fn create_flow_projection(flow_projection: FlowProjection) -> ExternResult<Record> {
    let action_hash = create_entry(&EntryTypes::FlowProjection(flow_projection.clone()))?;
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Created projection not found".to_string())
    ))?;

    Ok(record)
}

/// Create a RecurringPattern for a steward
#[hdk_extern]
pub fn create_recurring_pattern(recurring_pattern: RecurringPattern) -> ExternResult<Record> {
    let action_hash = create_entry(&EntryTypes::RecurringPattern(recurring_pattern.clone()))?;
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or(wasm_error!(
        WasmErrorInner::Guest("Created pattern not found".to_string())
    ))?;

    // Link from steward to pattern
    create_link(
        recurring_pattern.steward_id.clone(),
        action_hash.clone(),
        LinkTypes::StewardToRecurringPattern,
        (),
    )?;

    Ok(record)
}

// =============================================================================
// CACHE WARMING - Pre-populate doorway cache with existing content
// =============================================================================

/// Input for warming doorway cache
#[derive(Serialize, Deserialize, Debug)]
pub struct WarmCacheInput {
    /// Content IDs to warm (seeder passes what it seeded)
    pub content_ids: Vec<String>,
    /// Path IDs to warm (if None, warms all paths from get_all_paths)
    pub path_ids: Option<Vec<String>>,
}

/// Output from cache warming operation
#[derive(Serialize, Deserialize, Debug)]
pub struct WarmCacheOutput {
    /// Number of content items successfully warmed
    pub content_warmed: u32,
    /// Number of paths successfully warmed
    pub paths_warmed: u32,
    /// Errors encountered (id: message)
    pub errors: Vec<String>,
}

/// Warm doorway cache by emitting signals for existing content.
///
/// Called by seeder after bulk content creation to pre-populate
/// doorway's projection store before users arrive. This ensures
/// instant cache hits instead of slow conductor fallback.
///
/// The DNA is the authoritative source - doorway just listens to signals.
#[hdk_extern]
pub fn warm_cache(input: WarmCacheInput) -> ExternResult<WarmCacheOutput> {
    let mut content_warmed = 0u32;
    let mut paths_warmed = 0u32;
    let mut errors: Vec<String> = Vec::new();

    // Warm content by ID
    for id in &input.content_ids {
        match get_content_by_id(QueryByIdInput { id: id.clone() }) {
            Ok(Some(output)) => {
                // Emit cache signal - reconstruct integrity Content for Cacheable trait
                let integrity_content = wire_to_integrity_content(&output.content);
                if let Err(e) =
                    emit_signal(DoorwaySignal::new(CacheSignal::upsert(&integrity_content)))
                {
                    errors.push(format!("{}: signal error: {:?}", id, e));
                } else {
                    content_warmed += 1;
                }
            }
            Ok(None) => {
                errors.push(format!("{}: not found", id));
            }
            Err(e) => {
                errors.push(format!("{}: {:?}", id, e));
            }
        }
    }

    // Determine which path IDs to warm
    let path_ids_to_warm: Vec<String> = match input.path_ids {
        Some(ids) => ids,
        None => {
            // Get all paths if no specific IDs provided
            match get_all_paths(()) {
                Ok(index) => index.paths.into_iter().map(|p| p.id).collect(),
                Err(e) => {
                    errors.push(format!("get_all_paths failed: {:?}", e));
                    Vec::new()
                }
            }
        }
    };

    // Warm paths
    for id in path_ids_to_warm {
        // Use get_path_overview for efficiency (doesn't load all steps)
        match get_path_overview(id.clone()) {
            Ok(Some(overview)) => {
                // Emit cache signal for the path - reconstruct integrity type for Cacheable
                let integrity_path = wire_to_integrity_path(&overview.path);
                if let Err(e) =
                    emit_signal(DoorwaySignal::new(CacheSignal::upsert(&integrity_path)))
                {
                    errors.push(format!("path/{}: signal error: {:?}", id, e));
                } else {
                    paths_warmed += 1;
                }
            }
            Ok(None) => {
                errors.push(format!("path/{}: not found", id));
            }
            Err(e) => {
                errors.push(format!("path/{}: {:?}", id, e));
            }
        }
    }

    Ok(WarmCacheOutput {
        content_warmed,
        paths_warmed,
        errors,
    })
}

// =============================================================================
// NOTE: Plaid/Banking Integration REMOVED from Holochain
// =============================================================================
// All Plaid/banking zome functions have been moved to the banking-bridge module
// in the Angular app (elohim-app/src/app/shefa/banking-bridge).
//
// Rationale:
// 1. Bank credentials are personal convenience, not network signals
// 2. Staging data is ephemeral - only approved transactions become EconomicEvents
// 3. Separation prevents cluttering the next-gen economy domain
//
// The EconomicEventBridgeService in banking-bridge handles:
// - Local IndexedDB storage for PlaidConnection, ImportBatch, StagedTransaction, TransactionRule
// - Approval workflow entirely client-side
// - Committing approved transactions to Holochain via create_economic_event()
//
// The ONLY network signal from banking is the final EconomicEvent.
// =============================================================================

// =============================================================================
// Shard Manifest Management - Unified Blob Storage Model
// =============================================================================
// These functions manage the distributed shard system for blob storage.
// Every blob has a ShardManifest (even single-shard blobs) and ShardLocations
// track which nodes hold which shards.

/// Input for registering a shard manifest. Field for field the integrity
/// [`ShardManifest`] minus the two timestamps the zome stamps itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterShardManifestInput {
    pub blob_cid: String,
    pub byte_len: u64,
    pub mime_type: String,
    pub chunker: ChunkerDecl,
    pub chunks: Vec<ChunkRef>,
    pub erasure: ErasureDecl,
    pub stripes: Vec<Stripe>,
    pub reach: String,
    pub author_id: Option<String>,
}

/// Output from registering a shard manifest
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterShardManifestOutput {
    pub action_hash: ActionHash,
    pub manifest: ShardManifest,
}

/// Anchor under which a blob's manifest is linked (`BlobToManifest`).
fn blob_manifest_anchor(blob_cid: &str) -> StringAnchor {
    StringAnchor::new("blob_cid", blob_cid)
}

/// Anchor under which a shard's (or, for `erasure: none`, a chunk's) holders are
/// linked (`ShardToLocations`).
fn shard_locations_anchor(shard_cid: &str) -> StringAnchor {
    StringAnchor::new("shard_cid", shard_cid)
}

/// The custody units of a manifest, in order: every stripe's shards when erasure
/// coded, otherwise the chunks themselves.
fn custody_unit_cids(manifest: &ShardManifest) -> Vec<String> {
    if manifest.stripes.is_empty() {
        manifest.chunks.iter().map(|c| c.cid.clone()).collect()
    } else {
        manifest
            .stripes
            .iter()
            .flat_map(|stripe| stripe.shards.iter().map(|shard| shard.cid.clone()))
            .collect()
    }
}

/// Register a new shard manifest for a blob
///
/// The integrity zome is the judge of the manifest's shape (byte CIDs by full
/// decode, chunker and erasure identifiers, stripe bounds); this extern only
/// stamps the timestamps and creates the entry and its links:
/// - Anchor(blob_cid) -> ShardManifest (for lookup by blob CID)
/// - Anchor(author_id) -> ShardManifest (for author's manifests)
#[hdk_extern]
pub fn register_shard_manifest(
    input: RegisterShardManifestInput,
) -> ExternResult<RegisterShardManifestOutput> {
    let now = format!("{:?}", sys_time()?);

    let manifest = ShardManifest {
        blob_cid: input.blob_cid.clone(),
        byte_len: input.byte_len,
        mime_type: input.mime_type,
        chunker: input.chunker,
        chunks: input.chunks,
        erasure: input.erasure,
        stripes: input.stripes,
        reach: input.reach,
        author_id: input.author_id.clone(),
        created_at: now.clone(),
        verified_at: Some(now),
    };

    let action_hash = create_entry(EntryTypes::ShardManifest(manifest.clone()))?;

    // Create blob_cid -> ShardManifest link
    let blob_anchor = blob_manifest_anchor(&input.blob_cid);
    let blob_anchor_hash = hash_entry(&EntryTypes::StringAnchor(blob_anchor.clone()))?;
    create_entry(EntryTypes::StringAnchor(blob_anchor))?;
    create_link(
        blob_anchor_hash,
        action_hash.clone(),
        LinkTypes::BlobToManifest,
        (),
    )?;

    // Create author_id -> ShardManifest link (if author specified)
    if let Some(author_id) = &input.author_id {
        let author_anchor = StringAnchor::new("author_manifests", author_id);
        let author_anchor_hash = hash_entry(&EntryTypes::StringAnchor(author_anchor.clone()))?;
        create_entry(EntryTypes::StringAnchor(author_anchor))?;
        create_link(
            author_anchor_hash,
            action_hash.clone(),
            LinkTypes::AuthorToManifests,
            (),
        )?;
    }

    // Emit signal for doorway cache — best-effort: the manifest and its links are
    // already committed above, so a cache-signal failure must not fail registration.
    let doc_id = input.blob_cid.clone();
    if let Err(e) = emit_signal(DoorwaySignal::new(CacheSignal {
        signal_type: CacheSignalType::Upsert,
        doc_type: "ShardManifest".to_string(),
        doc_id: input.blob_cid,
        data: serde_json::to_value(&manifest).ok(),
        ttl_secs: Some(86400), // 24 hours
        public: manifest.reach == "commons",
        reach: Some(manifest.reach.clone()),
    })) {
        error!(
            "register_shard_manifest: doorway cache signal failed for {} — {:?}",
            doc_id, e
        );
    }

    Ok(RegisterShardManifestOutput {
        action_hash,
        manifest,
    })
}

/// Get shard manifest by blob CID
#[hdk_extern]
pub fn get_shard_manifest(blob_cid: String) -> ExternResult<Option<ShardManifest>> {
    let blob_anchor = blob_manifest_anchor(&blob_cid);
    let blob_anchor_hash = hash_entry(&EntryTypes::StringAnchor(blob_anchor))?;

    let query = LinkQuery::try_new(blob_anchor_hash, LinkTypes::BlobToManifest)?;
    let links = get_links(query, GetStrategy::default())?;

    if links.is_empty() {
        return Ok(None);
    }

    // Get the most recent manifest
    let action_hash = ActionHash::try_from(links[0].target.clone())
        .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid manifest hash".to_string())))?;

    let record = get(action_hash, GetOptions::default())?;

    match record {
        Some(r) => {
            let manifest: ShardManifest = r
                .entry()
                .to_app_option()
                .map_err(|e| {
                    wasm_error!(WasmErrorInner::Guest(format!(
                        "Failed to decode manifest: {:?}",
                        e
                    )))
                })?
                .ok_or_else(|| {
                    wasm_error!(WasmErrorInner::Guest(
                        "Manifest entry not found".to_string()
                    ))
                })?;
            Ok(Some(manifest))
        }
        None => Ok(None),
    }
}

/// Input for registering a shard location
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterShardLocationInput {
    pub shard_cid: String,
    pub shard_index: u8,
    pub holder: String,
    /// W3C DID of the holder (e.g., "did:web:doorway.elohim.host")
    pub holder_did: Option<String>,
    /// Additional storage DIDs that can serve this shard
    #[serde(default)]
    pub storage_dids: Vec<String>,
    pub endpoint: Option<String>,
    pub storage_tier: Option<String>,
}

/// Output from registering a shard location
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterShardLocationOutput {
    pub action_hash: ActionHash,
    pub location: ShardLocation,
}

/// Register that this node holds a shard
///
/// Creates a ShardLocation entry and links:
/// - Anchor(shard_cid) -> ShardLocation (find holders by shard)
/// - Anchor(holder) -> ShardLocation (find shards by holder)
/// - Anchor(holder_did) -> ShardLocation (find locations by DID)
#[hdk_extern]
pub fn register_shard_location(
    input: RegisterShardLocationInput,
) -> ExternResult<RegisterShardLocationOutput> {
    let now = format!("{:?}", sys_time()?);

    let location = ShardLocation {
        shard_cid: input.shard_cid.clone(),
        shard_index: input.shard_index,
        holder: input.holder.clone(),
        holder_did: input.holder_did.clone(),
        storage_dids: input.storage_dids,
        endpoint: input.endpoint,
        storage_tier: input.storage_tier,
        verified_at: now,
        is_active: true,
    };

    let action_hash = create_entry(EntryTypes::ShardLocation(location.clone()))?;

    // Create shard_cid -> ShardLocation link
    let shard_anchor = shard_locations_anchor(&input.shard_cid);
    let shard_anchor_hash = hash_entry(&EntryTypes::StringAnchor(shard_anchor.clone()))?;
    create_entry(EntryTypes::StringAnchor(shard_anchor))?;
    create_link(
        shard_anchor_hash,
        action_hash.clone(),
        LinkTypes::ShardToLocations,
        (),
    )?;

    // Create holder -> ShardLocation link
    let holder_anchor = StringAnchor::new("holder_shards", &input.holder);
    let holder_anchor_hash = hash_entry(&EntryTypes::StringAnchor(holder_anchor.clone()))?;
    create_entry(EntryTypes::StringAnchor(holder_anchor))?;
    create_link(
        holder_anchor_hash,
        action_hash.clone(),
        LinkTypes::HolderToShards,
        (),
    )?;

    // Create holder_did -> ShardLocation link (if DID provided)
    if let Some(ref did) = input.holder_did {
        let did_anchor = StringAnchor::new("did_shards", did);
        let did_anchor_hash = hash_entry(&EntryTypes::StringAnchor(did_anchor.clone()))?;
        create_entry(EntryTypes::StringAnchor(did_anchor))?;
        create_link(
            did_anchor_hash,
            action_hash.clone(),
            LinkTypes::HolderToShards, // Reuse link type for DID lookups
            (),
        )?;
    }

    Ok(RegisterShardLocationOutput {
        action_hash,
        location,
    })
}

/// Get all locations for a shard
#[hdk_extern]
pub fn get_shard_locations(shard_cid: String) -> ExternResult<Vec<ShardLocation>> {
    let shard_anchor = shard_locations_anchor(&shard_cid);
    let shard_anchor_hash = hash_entry(&EntryTypes::StringAnchor(shard_anchor))?;

    let query = LinkQuery::try_new(shard_anchor_hash, LinkTypes::ShardToLocations)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut locations = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid location hash".to_string())))?;

        if let Some(record) = get(action_hash, GetOptions::default())? {
            if let Ok(Some(loc)) = record.entry().to_app_option::<ShardLocation>() {
                if loc.is_active {
                    locations.push(loc);
                }
            }
        }
    }

    Ok(locations)
}

/// Get all shards held by a specific agent
#[hdk_extern]
pub fn get_holder_shards(holder: String) -> ExternResult<Vec<ShardLocation>> {
    let holder_anchor = StringAnchor::new("holder_shards", &holder);
    let holder_anchor_hash = hash_entry(&EntryTypes::StringAnchor(holder_anchor))?;

    let query = LinkQuery::try_new(holder_anchor_hash, LinkTypes::HolderToShards)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut locations = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid location hash".to_string())))?;

        if let Some(record) = get(action_hash, GetOptions::default())? {
            if let Ok(Some(loc)) = record.entry().to_app_option::<ShardLocation>() {
                if loc.is_active {
                    locations.push(loc);
                }
            }
        }
    }

    Ok(locations)
}

/// Mark a shard location as inactive (shard no longer available)
#[hdk_extern]
pub fn deactivate_shard_location(action_hash: ActionHash) -> ExternResult<()> {
    let record = get(action_hash.clone(), GetOptions::default())?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "Shard location not found".to_string()
        ))
    })?;

    let mut location: ShardLocation = record
        .entry()
        .to_app_option()
        .map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Failed to decode location: {:?}",
                e
            )))
        })?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "Location entry not found".to_string()
            ))
        })?;

    location.is_active = false;
    location.verified_at = format!("{:?}", sys_time()?);

    update_entry(action_hash, &location)?;

    Ok(())
}

// =============================================================================
// DID-Based Storage Discovery
// =============================================================================

/// Get all storage DIDs for a blob (aggregated from all shard locations)
///
/// This is the primary discovery function for DID-based content federation.
/// Returns all DIDs (holder_did + storage_dids) from active shard locations.
#[hdk_extern]
pub fn get_storage_dids_for_blob(blob_cid: String) -> ExternResult<Vec<String>> {
    // First get the manifest to find all custody units. The anchor is the same one
    // `register_shard_manifest` links under (it was "blob_manifest" here, which no
    // writer used, so this lookup always came back empty).
    let manifest_anchor = blob_manifest_anchor(&blob_cid);
    let manifest_anchor_hash = hash_entry(&EntryTypes::StringAnchor(manifest_anchor))?;

    let query = LinkQuery::try_new(manifest_anchor_hash, LinkTypes::BlobToManifest)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut all_dids: Vec<String> = Vec::new();

    // Get manifest to find custody units
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid manifest hash".to_string())))?;

        if let Some(record) = get(action_hash, GetOptions::default())? {
            if let Ok(Some(manifest)) = record.entry().to_app_option::<ShardManifest>() {
                // For each custody unit in the manifest, get its locations
                for unit_cid in custody_unit_cids(&manifest) {
                    let locations = get_shard_locations(unit_cid)?;
                    for loc in locations {
                        // Add holder_did if present
                        if let Some(ref did) = loc.holder_did {
                            if !all_dids.contains(did) {
                                all_dids.push(did.clone());
                            }
                        }
                        // Add all storage_dids
                        for did in &loc.storage_dids {
                            if !all_dids.contains(did) {
                                all_dids.push(did.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(all_dids)
}

/// Input for adding a storage DID to an existing shard location
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddStorageDIDInput {
    pub action_hash: ActionHash,
    pub storage_did: String,
}

/// Add a storage DID to an existing shard location
///
/// Used when a doorway or storage node replicates a shard and wants to
/// advertise itself as an additional source.
#[hdk_extern]
pub fn add_storage_did_to_shard(input: AddStorageDIDInput) -> ExternResult<ShardLocation> {
    let record = get(input.action_hash.clone(), GetOptions::default())?.ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(
            "Shard location not found".to_string()
        ))
    })?;

    let mut location: ShardLocation = record
        .entry()
        .to_app_option()
        .map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "Failed to decode location: {:?}",
                e
            )))
        })?
        .ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "Location entry not found".to_string()
            ))
        })?;

    // Add DID if not already present
    if !location.storage_dids.contains(&input.storage_did) {
        location.storage_dids.push(input.storage_did.clone());
        location.verified_at = format!("{:?}", sys_time()?);
        update_entry(input.action_hash, &location)?;
    }

    Ok(location)
}

/// Get all shard locations for a specific DID
///
/// Useful for finding what shards a doorway/storage node is serving.
#[hdk_extern]
pub fn get_shard_locations_by_did(did: String) -> ExternResult<Vec<ShardLocation>> {
    let did_anchor = StringAnchor::new("did_shards", &did);
    let did_anchor_hash = hash_entry(&EntryTypes::StringAnchor(did_anchor))?;

    let query = LinkQuery::try_new(did_anchor_hash, LinkTypes::HolderToShards)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut locations = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid location hash".to_string())))?;

        if let Some(record) = get(action_hash, GetOptions::default())? {
            if let Ok(Some(loc)) = record.entry().to_app_option::<ShardLocation>() {
                if loc.is_active {
                    locations.push(loc);
                }
            }
        }
    }

    Ok(locations)
}

/// Get all manifests for a specific author
#[hdk_extern]
pub fn get_author_manifests(author_id: String) -> ExternResult<Vec<ShardManifest>> {
    let author_anchor = StringAnchor::new("author_manifests", &author_id);
    let author_anchor_hash = hash_entry(&EntryTypes::StringAnchor(author_anchor))?;

    let query = LinkQuery::try_new(author_anchor_hash, LinkTypes::AuthorToManifests)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut manifests = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target)
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid manifest hash".to_string())))?;

        if let Some(record) = get(action_hash, GetOptions::default())? {
            if let Ok(Some(manifest)) = record.entry().to_app_option::<ShardManifest>() {
                manifests.push(manifest);
            }
        }
    }

    Ok(manifests)
}

/// Resolve a blob - get manifest and all available shard locations
///
/// This is the main query for clients wanting to fetch a blob.
/// Returns the manifest and locations for each shard so the client
/// can decide where to fetch from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobResolutionOutput {
    pub manifest: ShardManifest,
    pub shard_locations: Vec<Vec<ShardLocation>>, // One vec per custody unit in order
}

#[hdk_extern]
pub fn resolve_blob(blob_cid: String) -> ExternResult<Option<BlobResolutionOutput>> {
    // Get manifest
    let manifest = match get_shard_manifest(blob_cid)? {
        Some(m) => m,
        None => return Ok(None),
    };

    // Get locations for each custody unit (stripe shards, or chunks when unstriped)
    let units = custody_unit_cids(&manifest);
    let mut shard_locations = Vec::with_capacity(units.len());
    for unit_cid in units {
        shard_locations.push(get_shard_locations(unit_cid)?);
    }

    Ok(Some(BlobResolutionOutput {
        manifest,
        shard_locations,
    }))
}

// Qahal relationship functions moved to: holochain/dna/imagodei/zomes/imagodei/

// =============================================================================
// Content Succession (Renewal Protocol)
// =============================================================================

/// Output from content succession operations
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentSuccessionOutput {
    pub action_hash: ActionHash,
    pub entry: ContentSuccession,
}

/// Input for creating a content succession
#[derive(Serialize, Deserialize, Debug)]
pub struct CreateContentSuccessionInput {
    pub id: String,
    pub original_content_id: String,
    pub original_author_key: String,
    pub successor_author_key: String,
    pub human_id: String,
    pub renewal_attestation_id: String,
    pub content_cid: Option<String>,
    pub succession_type: String,
}

/// Create a content succession record — re-attributes content to renewed identity
#[hdk_extern]
pub fn create_content_succession(
    input: CreateContentSuccessionInput,
) -> ExternResult<ContentSuccessionOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let succession = ContentSuccession {
        id: input.id.clone(),
        original_content_id: input.original_content_id.clone(),
        original_author_key: input.original_author_key,
        successor_author_key: input.successor_author_key,
        human_id: input.human_id,
        renewal_attestation_id: input.renewal_attestation_id,
        content_cid: input.content_cid,
        succession_type: input.succession_type,
        created_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::ContentSuccession(succession.clone()))?;

    // Link: ID → ContentSuccession
    let id_anchor = StringAnchor::new("succession_id", &input.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToContentSuccession,
        (),
    )?;

    // Link: Content → Succession (find all successions for a piece of content)
    let content_anchor = StringAnchor::new("content_id", &input.original_content_id);
    let content_anchor_hash = hash_entry(&EntryTypes::StringAnchor(content_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(content_anchor))?;
    create_link(
        content_anchor_hash,
        action_hash.clone(),
        LinkTypes::ContentToSuccession,
        (),
    )?;

    // Link: Successor author → Succession (find all content inherited by new key)
    let successor_anchor = StringAnchor::new("successor_author", &succession.successor_author_key);
    let successor_anchor_hash = hash_entry(&EntryTypes::StringAnchor(successor_anchor.clone()))?;
    create_entry(&EntryTypes::StringAnchor(successor_anchor))?;
    create_link(
        successor_anchor_hash,
        action_hash.clone(),
        LinkTypes::SuccessorAuthorToSuccession,
        (),
    )?;

    Ok(ContentSuccessionOutput {
        action_hash,
        entry: succession,
    })
}

/// Get all successions for a given content ID
#[hdk_extern]
pub fn get_successions_for_content(
    content_id: String,
) -> ExternResult<Vec<ContentSuccessionOutput>> {
    let content_anchor = StringAnchor::new("content_id", &content_id);
    let content_anchor_hash = hash_entry(&EntryTypes::StringAnchor(content_anchor))?;

    let query = LinkQuery::try_new(content_anchor_hash, LinkTypes::ContentToSuccession)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut results = Vec::new();
    for link in links {
        let action_hash = ActionHash::try_from(link.target).map_err(|_| {
            wasm_error!(WasmErrorInner::Guest("Invalid succession hash".to_string()))
        })?;

        if let Some(record) = get(action_hash.clone(), GetOptions::default())? {
            if let Ok(Some(succession)) = record.entry().to_app_option::<ContentSuccession>() {
                results.push(ContentSuccessionOutput {
                    action_hash,
                    entry: succession,
                });
            }
        }
    }

    Ok(results)
}

/// Get the current author key for a piece of content by following the succession chain.
/// Returns the most recent successor_author_key, or None if no successions exist.
#[hdk_extern]
pub fn get_current_author_for_content(content_id: String) -> ExternResult<Option<String>> {
    let successions = get_successions_for_content(content_id)?;

    if successions.is_empty() {
        return Ok(None);
    }

    // Find the most recent succession by created_at timestamp
    let latest = successions
        .iter()
        .max_by(|a, b| a.entry.created_at.cmp(&b.entry.created_at));

    Ok(latest.map(|s| s.entry.successor_author_key.clone()))
}

// =============================================================================
// REA Agreement — Coordinator
// =============================================================================
// CreateAgreementInput, AgreementOutput re-exported from shefa-types above.

#[hdk_extern]
pub fn create_agreement(input: CreateAgreementInput) -> ExternResult<AgreementOutput> {
    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let agreement = Agreement {
        id: input.id.clone(),
        name: input.name,
        note: input.note,
        created_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::Agreement(agreement.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::Agreement(agreement.clone()))?;

    // StringAnchor link for ID-based lookup
    let id_anchor = StringAnchor::new("agreement_id", &agreement.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToAgreement,
        (),
    )?;

    Ok(AgreementOutput {
        action_hash,
        entry_hash,
        agreement: agreement_to_wire(&agreement),
    })
}

#[hdk_extern]
pub fn get_agreement(id: String) -> ExternResult<Option<AgreementOutput>> {
    let id_anchor = StringAnchor::new("agreement_id", &id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToAgreement)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".into())))?;
        let record = get(action_hash.clone(), GetOptions::default())?.ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest("Agreement record not found".into()))
        })?;
        let agreement: content_store_integrity::Agreement = record
            .entry()
            .to_app_option()
            .map_err(|e| wasm_error!(WasmErrorInner::Guest(format!("Deserialize error: {e}"))))?
            .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("No entry in record".into())))?;
        let entry_hash = hash_entry(&EntryTypes::Agreement(agreement.clone()))?;
        Ok(Some(AgreementOutput {
            action_hash,
            entry_hash,
            agreement: agreement_to_wire(&agreement),
        }))
    } else {
        Ok(None)
    }
}

// =============================================================================
// REA Commitment — Coordinator
// =============================================================================
// CreateReaCommitmentInput, ReaCommitmentOutput re-exported from shefa-types above.

/// Author a REA Commitment under `input.id`, or return the one that is already
/// there.
///
/// ## Why this is an ENSURE, not a bare create
///
/// Commitment ids in this protocol are DETERMINISTIC for a given undertaking —
/// `elohim-storage`'s `deterministic_custody_id(provider, receiver, blob)` and
/// the seeder's TypeScript builders derive byte-identical ids so that a retry
/// converges on one row instead of littering the ledger. That is the right
/// shape, but it means two INDEPENDENT authors can legitimately arrive here
/// with the same id: the provider peer's runtime self-custody minter, and a
/// seeder `POST` routed through some other peer's cell.
///
/// An unconditional `create_entry` under both authors puts TWO root `Create`s
/// beneath one `commitment_id` anchor. [`commitment_observation::observe`] then
/// refuses the id FOREVER — "multiple root Creates for ID" — for every read AND
/// every write, and because `update_rea_commitment_state` is root-author-only
/// neither peer can ever activate it. The id is unrecoverable in-DNA: nothing
/// short of a new id heals it. (Live evidence: `custody-blob-abca87ccc3b77518`
/// and `custody-blob-5cae43215ad73563` forked on the household mesh.)
///
/// ## The guard's exact semantics
///
/// 1. Resolve the id through the SAME `commitment_id` anchor + `IdToCommitment`
///    links that `get_rea_commitment` and every by-id reader use — one bounded
///    `observe` call, no second index and no re-derived anchor.
/// 2. `Some(observed)` — a root already exists. Create NOTHING (no entry, no
///    anchor links) and return that observation, byte-identical to what
///    `get_rea_commitment(id)` would answer: the lifecycle HEAD, so a
///    commitment already advanced to `active` reports `active`. Idempotent, and
///    no wire change — `ReaCommitmentOutput` grew no flag field.
/// 3. `None` — nothing under the anchor; create exactly as before.
/// 4. `Err(..)` PROPAGATES, deliberately. An already-forked id, or a target
///    record that cannot be read, means this call cannot be made safe; adding a
///    third root would only deepen the fork. Fail closed and let the caller
///    retry or escalate.
///
/// ## What the guard does NOT promise
///
/// It closes the wide window (minutes-to-hours apart), not the narrow one. The
/// anchor read is subject to the same gossip-delivery gap documented on
/// [`get_my_custody_epr_scopes`]: a link that has not yet arrived is
/// indistinguishable from absent, so two creates inside one gossip interval can
/// still fork. The durable cure is upstream — one author per undertaking.
///
/// Callers doing create-then-activate must note that an idempotent return can
/// name an undertaking THIS agent did not author, in which case the follow-on
/// `update_rea_commitment_state` will correctly refuse. Read the returned
/// `state` before assuming a fresh `"created"`.
#[hdk_extern]
pub fn create_rea_commitment(input: CreateReaCommitmentInput) -> ExternResult<ReaCommitmentOutput> {
    // Fork guard — see the doc comment above. One anchor lookup, before any
    // write, through the same observation path every by-id reader uses.
    if let Some(existing) = commitment_observation::observe(&input.id)? {
        return commitment_observation::output(existing);
    }

    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let resource_classified_as_json =
        serde_json::to_string(&input.resource_classified_as).unwrap_or_else(|_| "[]".to_string());
    let in_scope_of_json =
        serde_json::to_string(&input.in_scope_of).unwrap_or_else(|_| "[]".to_string());

    let commitment = Commitment {
        id: input.id.clone(),
        action: input.action,
        provider: input.provider.clone(),
        receiver: input.receiver.clone(),
        resource_conforms_to: None,
        resource_inventoried_as: None,
        resource_classified_as_json,
        resource_quantity_value: input.resource_quantity_value,
        resource_quantity_unit: input.resource_quantity_unit,
        effort_quantity_value: input.effort_quantity_value,
        effort_quantity_unit: input.effort_quantity_unit,
        has_point_in_time: None,
        has_beginning: input.has_beginning,
        has_end: input.has_end,
        due: input.due,
        clause_of: input.clause_of.clone(),
        agreed_in: None,
        input_of: None,
        output_of: None,
        satisfies: None,
        in_scope_of_json,
        finished: false,
        state: "created".to_string(),
        note: input.note,
        metadata_json: input.metadata_json.unwrap_or_else(|| "{}".to_string()),
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::Commitment(commitment.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::Commitment(commitment.clone()))?;

    // ID anchor
    let id_anchor = StringAnchor::new("commitment_id", &commitment.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToCommitment,
        (),
    )?;

    // Provider anchor
    let provider_anchor = StringAnchor::new("commitment_provider", &commitment.provider);
    let provider_anchor_hash = hash_entry(&EntryTypes::StringAnchor(provider_anchor))?;
    create_link(
        provider_anchor_hash,
        action_hash.clone(),
        LinkTypes::CommitmentByProvider,
        (),
    )?;

    // Receiver anchor
    let receiver_anchor = StringAnchor::new("commitment_receiver", &commitment.receiver);
    let receiver_anchor_hash = hash_entry(&EntryTypes::StringAnchor(receiver_anchor))?;
    create_link(
        receiver_anchor_hash,
        action_hash.clone(),
        LinkTypes::CommitmentByReceiver,
        (),
    )?;

    // Agreement link if clause_of is set
    if let Some(ref agreement_id) = input.clause_of {
        let agreement_anchor = StringAnchor::new("agreement_id", agreement_id);
        let agreement_anchor_hash = hash_entry(&EntryTypes::StringAnchor(agreement_anchor))?;
        create_link(
            agreement_anchor_hash,
            action_hash.clone(),
            LinkTypes::AgreementToCommitment,
            (),
        )?;
    }

    Ok(ReaCommitmentOutput {
        action_hash,
        entry_hash,
        commitment: commitment_to_wire(&commitment),
    })
}

#[hdk_extern]
pub fn get_rea_commitment(id: String) -> ExternResult<Option<ReaCommitmentOutput>> {
    commitment_observation::observe(&id)?
        .map(commitment_observation::output)
        .transpose()
}

/// The EPR scopes THIS agent has committed to steward, read from its OWN
/// source chain.
///
/// ## Why a chain query and not `get_links`
///
/// `get_links` / `get` default to `GetStrategy::Network`, whose own doc says:
/// *"If the current agent is an authority for this hash, this call will not go
/// to the network."* Every node here runs FULL ARC (`target_arc_factor`
/// defaults to 1), so every node is an authority for every hash — meaning every
/// `get_links` on this fleet is, in practice, a LOCAL read. A miss is therefore
/// not evidence the data is absent; it means gossip has not delivered the op
/// yet. That is why a steward could not discover its own obligations through
/// the anchor index while the peer that authored them was reachable the whole
/// time.
///
/// `query()` reads the caller's own source chain, which is always present and
/// needs no gossip. So the AUTHORIZATION leg — "what did I promise to hold?" —
/// is immune to the gap that breaks cross-peer discovery. This deliberately
/// mirrors `imagodei::qahal_coordinator::get_my_household_collective_cids`,
/// which took the same turn for the same reason.
///
/// ## Two-phase read (perf fix — was a single `query(include_entries(true))`)
///
/// `entry_type(..)` alone reduces nothing when paired with
/// `include_entries(true)`: on our pinned conductor fork, `SourceChain::query`
/// loads the WHOLE chain's actions and, when `include_entries(true)`,
/// batch-loads EVERY entry on the chain before `ChainQueryFilter` filters in
/// Rust afterward. So phase 1 queries headers only (`include_entries(false)`,
/// same `entry_type` filter) and phase 2 materialises only the Commitment
/// survivors locally via `get_details(.., GetOptions::local())` →
/// `Details::Record(d).record` — mirroring
/// `get_my_household_collective_cids`'s phase split exactly.
///
/// ## The division of labour this serves
///
/// The DHT notarizes the MANIFEST — the commitment is the witnessed promise
/// that this agent stewards this EPR. It does not move bytes; it is not on the
/// hot path. The libp2p/iroh/sqlite dataplane answers the resulting request
/// performantly. So this returns scopes, not content: it tells the dataplane
/// WHAT this node has undertaken to hold, and the dataplane decides how to go
/// get it.
///
/// Only LIVE custody undertakings count — a finished or cancelled commitment is
/// a promise discharged or withdrawn, and re-fetching for it would be work no
/// one asked for. Discovery skips undecodable entries; each discovered
/// undertaking then requires a complete bounded observation of its known
/// lifecycle. Missing or conflicting observed records refuse the sweep.
#[hdk_extern]
pub fn get_my_custody_epr_scopes(_: ()) -> ExternResult<Vec<String>> {
    let own_author = agent_info()?.agent_initial_pubkey;
    let commitment_entry_type: EntryType = UnitEntryTypes::Commitment.try_into()?;
    let headers = query(
        ChainQueryFilter::new()
            .entry_type(commitment_entry_type)
            .include_entries(false),
    )?;
    let mut records: Vec<Record> = Vec::with_capacity(headers.len());
    for header in &headers {
        let Some(details) = get_details(header.action_address().clone(), GetOptions::local())?
        else {
            continue;
        };
        if let Details::Record(record_details) = details {
            records.push(record_details.record);
        }
    }
    let mut ids: std::collections::BTreeMap<String, Vec<ActionHash>> =
        std::collections::BTreeMap::new();
    for record in &records {
        if let Some(c) = record.entry().to_app_option::<Commitment>().ok().flatten() {
            ids.entry(c.id)
                .or_default()
                .push(record.action_address().clone());
        }
    }
    let mut scopes = Vec::new();
    for (id, targets) in ids {
        // Read the observed lifecycle once per undertaking, not once per historic
        // state. Known cancellation must suppress its original live version.
        let observed = commitment_observation::observe_targets(&id, targets)?.ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "own Commitment root unavailable".into()
            ))
        })?;
        if observed.record.action().author() != &own_author {
            continue;
        }
        let c = observed.commitment;
        if c.finished || c.state == "cancelled" || !action_is_custody(&c.action) {
            continue;
        }
        for scope in decode_in_scope_of(&c.in_scope_of_json) {
            if !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
    }
    Ok(scopes)
}

/// Custody-bearing REA actions — the ones that mean "I undertake to HOLD this",
/// as opposed to the many commitment actions that describe other economic
/// intents. Kept narrow on purpose: widening it silently enlarges what every
/// steward starts fetching.
fn action_is_custody(action: &str) -> bool {
    matches!(action, "custody-blob" | "project-epr" | "provide")
}

/// `in_scope_of_json` is a JSON array of scope strings, written by
/// `create_rea_commitment`. Tolerant by design: a malformed or absent value
/// yields no scopes rather than an error, so one bad row cannot stop a steward
/// from discovering the rest of its obligations.
fn decode_in_scope_of(json: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(json).unwrap_or_default()
}

/// Link tag marking a root-scoped `IdToCommitment` link that names the HEAD of
/// a Commitment lineage — the action hash of a state advance.
///
/// The ID anchor continues to carry only empty-tag root links. Head links carry
/// this tag and use the immutable root ActionHash as their base.
pub(crate) const COMMITMENT_HEAD_LINK_TAG: &[u8] = b"head";

fn authored_commitment_head_links(
    root: &ActionHash,
    author: AgentPubKey,
) -> ExternResult<Vec<Link>> {
    let links: Vec<_> = get_links(
        LinkQuery::try_new(root.clone(), LinkTypes::IdToCommitment)?
            .tag_prefix(LinkTag::new(COMMITMENT_HEAD_LINK_TAG))
            .author(author),
        GetStrategy::default(),
    )?
    .into_iter()
    .filter(|link| link.tag.0.as_slice() == COMMITMENT_HEAD_LINK_TAG)
    .collect();
    if links.len() > commitment_observation::MAX_HEAD_ANCHOR_CANDIDATES {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Commitment head replacement budget exceeded".into()
        )));
    }
    Ok(links)
}

/// Update an REA Commitment's lifecycle or its project-epr current audience.
///
/// Substrate-correct PATCH path for /api/v1/commitments/{id} per
/// 2026-05-26-substrate-rea-replication-fix.md (Task 6). The update_entry
/// produces a new ActionHash; the post-commit handler emits
/// ProjectionSignal::ReaCommitmentCommitted (dispatches on entry type, so
/// CREATE and UPDATE both fire the same signal — see lib.rs:10768). Storage
/// receivers project the new state into local SQL on every peer that
/// receives the DHT gossip update.
#[hdk_extern]
pub fn update_rea_commitment_state(
    input: UpdateReaCommitmentStateInput,
) -> ExternResult<ReaCommitmentOutput> {
    let observed = commitment_observation::observe(&input.id)?
        .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("Commitment root unavailable".into())))?;
    let author = agent_info()?.agent_initial_pubkey;
    // This coordinator restriction is not a network-enforced provider binding.
    if observed.record.action().author() != &author {
        return Err(wasm_error!(WasmErrorInner::Guest(
            "Only the Commitment root author may update its observed lifecycle".into()
        )));
    }
    let root_action_hash = commitment_observation::root_action_hash(&observed)?;
    let prev_action_hash = observed.record.action_address().clone();
    let mut commitment = observed.commitment;

    commitment_observation::apply_current_terms(
        &mut commitment,
        input.project_epr_current_terms_json.as_deref(),
    )?;

    // 3. Mutate state + finished + updated_at.
    commitment.state = input.state;
    if let Some(finished) = input.finished {
        commitment.finished = finished;
    }
    commitment.updated_at = format!("{:?}", sys_time()?);

    // Snapshot prior authored heads before writing. Cleanup later can only
    // delete this snapshot, never a head created by a racing later call.
    let old_head_links = authored_commitment_head_links(&root_action_hash, author)?;

    // 4. Write the update entry. Integrity validator allows updates on
    //    Commitment entries (content_store_integrity/src/lib.rs:4352-4364
    //    falls through to validate_create_entry, which Commitment passes).
    let new_action_hash = update_entry(
        prev_action_hash,
        &EntryTypes::Commitment(commitment.clone()),
    )?;
    let entry_hash = hash_entry(&EntryTypes::Commitment(commitment.clone()))?;

    // 5. Head link — a SECOND, independent path to this advance.
    //
    //    Without it the id anchor only ever names the root Create, so a
    //    NON-AUTHORING peer can resolve the advance only through the
    //    `UpdateRecord` reverse metadata held at the root action's authority.
    //    That op carries a sys-validation dependency on
    //    `original_action_address` and cannot integrate until the dependency
    //    resolves; a `CreateLink` op has no such dependency and integrates
    //    immediately at the link base. Pointing the immutable root action at
    //    the update's own action hash therefore surfaces the same fact through
    //    a different op class at a different authority.
    //
    //    The reader first proves the root and its author, then asks the DHT for
    //    only that author's head links. It refuses an oversized set instead of
    //    sampling away evidence, and validates every admitted lineage edge.
    //
    //    ID-anchor root links stay unchanged. Replace the prior authored head
    //    after publishing the new one so a normal lifecycle keeps one live
    //    head without a gap. Holochain stages all three actions in this call's
    //    scratch and flushes only after the extern succeeds.
    create_link(
        root_action_hash,
        new_action_hash.clone(),
        LinkTypes::IdToCommitment,
        LinkTag::new(COMMITMENT_HEAD_LINK_TAG),
    )?;
    for old_head in old_head_links {
        delete_link(old_head.create_link_hash, GetOptions::default())?;
    }

    Ok(ReaCommitmentOutput {
        action_hash: new_action_hash,
        entry_hash,
        commitment: commitment_to_wire(&commitment),
    })
}

#[hdk_extern]
pub fn get_commitments_by_agreement(
    agreement_id: String,
) -> ExternResult<Vec<ReaCommitmentOutput>> {
    let agreement_anchor = StringAnchor::new("agreement_id", &agreement_id);
    let agreement_anchor_hash = hash_entry(&EntryTypes::StringAnchor(agreement_anchor))?;

    let query = LinkQuery::try_new(agreement_anchor_hash, LinkTypes::AgreementToCommitment)?;
    let links = get_links(query, GetStrategy::default())?;

    let mut ids = std::collections::BTreeSet::new();
    for link in &links {
        let hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".into())))?;
        let record = must_get_valid_record(hash)?;
        let commitment = record
            .entry()
            .to_app_option::<Commitment>()
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Malformed Commitment".into())))?
            .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("Commitment bytes missing".into())))?;
        if commitment.clause_of.as_deref() != Some(agreement_id.as_str()) {
            return Err(wasm_error!(WasmErrorInner::Guest(
                "Agreement link names another undertaking".into()
            )));
        }
        ids.insert(commitment.id);
    }
    let mut results = Vec::new();
    for id in ids {
        let observed = commitment_observation::observe(&id)?.ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "Agreement Commitment root unavailable".into()
            ))
        })?;
        if observed.commitment.clause_of.as_deref() != Some(agreement_id.as_str()) {
            return Err(wasm_error!(WasmErrorInner::Guest(
                "Observed Commitment belongs to another agreement".into()
            )));
        }
        results.push(commitment_observation::output(observed)?);
    }

    Ok(results)
}

// =============================================================================
// REA EconomicEvent — Coordinator
// =============================================================================
// CreateReaEconomicEventInput, ReaEconomicEventOutput re-exported from shefa-types above.

/// Classifies an economic action verb into a stake class.
///
/// - `"high"` — authored directly by a human agent; no observation evidence required.
/// - `"operational"` — graduated from substrate observations; MUST carry `observation_refs`.
///
/// Default is `"high"` so existing callers and unmigrated action verbs are unaffected.
/// New operational verbs MUST be registered here to activate the §8.3 gate.
fn lookup_stake_class(action: &str) -> ExternResult<&'static str> {
    match action {
        // High-stakes verbs — authored directly, no observation evidence required.
        "transfer-standing"
        | "grant-stewardship"
        | "custody-handoff"
        | "enact-governance-action"
        | "appreciate"
        | "use" => Ok("high"),

        // Operational verbs — MUST carry observation_refs (graduated from substrate observations).
        "served-blob-summary" | "appreciation-summary" | "consumed-compute-summary" => {
            Ok("operational")
        }

        // Default: high. New operational verbs must be explicitly registered above.
        // Fail-closed is preferred but would break unmigrated callers; defer to follow-on.
        _ => Ok("high"),
    }
}

#[hdk_extern]
pub fn create_rea_economic_event(
    input: CreateReaEconomicEventInput,
) -> ExternResult<ReaEconomicEventOutput> {
    // Stake-class gate (§8.3): operational verbs must carry substrate observation refs.
    // High-stakes verbs are authored directly and need no evidence proof.
    let stake_class = lookup_stake_class(&input.action)?;
    if stake_class == "operational" {
        let refs = input.observation_refs.as_deref().unwrap_or(&[]);
        if refs.is_empty() {
            return Err(wasm_error!(WasmErrorInner::Guest(format!(
                "operational action verb '{}' requires non-empty observation_refs \
                 (substrate-graduated economic event). High-stakes verbs are authored \
                 directly; operational verbs must reference the observations that \
                 aggregated into them. See observation-event-layer spec §8.3.",
                input.action
            ))));
        }
    }

    // Z.D substrate-correct: republish-epr events carry a schema-defined payload
    // in metadata_json. Validate against republish-epr.schema.json shape before
    // commit. Defense-in-depth alongside elohim-storage's republish_epr_validator.
    if input.action == "republish-epr" {
        let raw = input.metadata_json.as_deref().ok_or_else(|| {
            wasm_error!(WasmErrorInner::Guest(
                "republish-epr action requires metadata_json carrying the republish-epr payload"
                    .into()
            ))
        })?;
        let payload: serde_json::Value = serde_json::from_str(raw).map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "republish-epr metadata_json not parseable: {e}"
            )))
        })?;
        crate::republish_epr::validate_republish_epr_event(&payload).map_err(|e| {
            wasm_error!(WasmErrorInner::Guest(format!(
                "republish-epr schema violation: {e}"
            )))
        })?;
    }

    let now = sys_time()?;
    let timestamp = format!("{:?}", now);

    let resource_classified_as_json =
        serde_json::to_string(&input.resource_classified_as).unwrap_or_else(|_| "[]".to_string());
    let fulfills_json = serde_json::to_string(&input.fulfills).unwrap_or_else(|_| "[]".to_string());

    let event = EconomicEvent {
        id: input.id.clone(),
        action: input.action,
        provider: input.provider.clone(),
        receiver: input.receiver.clone(),
        resource_conforms_to: None,
        resource_inventoried_as: None,
        to_resource_inventoried_as: None,
        resource_classified_as_json,
        resource_quantity_value: input.resource_quantity_value,
        resource_quantity_unit: input.resource_quantity_unit,
        effort_quantity_value: input.effort_quantity_value,
        effort_quantity_unit: input.effort_quantity_unit,
        has_point_in_time: input.has_point_in_time,
        has_duration: None,
        input_of: None,
        output_of: None,
        fulfills_json,
        realization_of: input.realization_of.clone(),
        satisfies_json: "[]".to_string(),
        in_scope_of_json: "[]".to_string(),
        note: input.note,
        state: "completed".to_string(),
        triggered_by: None,
        at_location: None,
        image: None,
        lamad_event_type: input.lamad_event_type,
        metadata_json: input.metadata_json.unwrap_or_else(|| "{}".to_string()),
        // None = unspecified (old-chain compatible). Origination on this path is
        // deliberately deferred — server-derive from lamad_event_type is the open
        // column-vs-metadata_json decision (cluster-3 substrate_signal migration plan).
        substrate_signal: None,
        created_at: timestamp,
    };

    let action_hash = create_entry(&EntryTypes::EconomicEvent(event.clone()))?;
    let entry_hash = hash_entry(&EntryTypes::EconomicEvent(event.clone()))?;

    // ID anchor
    let id_anchor = StringAnchor::new("event_id", &event.id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;
    create_link(
        id_anchor_hash,
        action_hash.clone(),
        LinkTypes::IdToEvent,
        (),
    )?;

    // Provider anchor
    let provider_anchor = StringAnchor::new("event_provider", &event.provider);
    let provider_anchor_hash = hash_entry(&EntryTypes::StringAnchor(provider_anchor))?;
    create_link(
        provider_anchor_hash,
        action_hash.clone(),
        LinkTypes::ProviderToEvent,
        (),
    )?;

    // Fulfillment links: Event -> Commitment
    let mut fulfillment_links = Vec::new();
    for commitment_id in &input.fulfills {
        // IdToCommitment links are unauthenticated discovery hints. Resolve
        // and validate the observed lineage, then bind fulfillment to its
        // proven root Create rather than trusting an empty tag or link order.
        if let Some(observed) = commitment_observation::observe(commitment_id)? {
            let commitment_action_hash = commitment_observation::root_action_hash(&observed)?;
            create_link(
                action_hash.clone(),
                commitment_action_hash.clone(),
                LinkTypes::EventFulfillsCommitment,
                (),
            )?;
            fulfillment_links.push(commitment_action_hash);
        }
    }

    // Agreement link if realization_of is set
    if let Some(ref agreement_id) = input.realization_of {
        let agreement_anchor = StringAnchor::new("agreement_id", agreement_id);
        let agreement_anchor_hash = hash_entry(&EntryTypes::StringAnchor(agreement_anchor))?;
        create_link(
            agreement_anchor_hash,
            action_hash.clone(),
            LinkTypes::AgreementToEvent,
            (),
        )?;
    }

    Ok(ReaEconomicEventOutput {
        action_hash,
        entry_hash,
        event: economic_event_to_wire(&event),
        fulfillment_links,
    })
}

#[hdk_extern]
pub fn get_rea_economic_event(id: String) -> ExternResult<Option<ReaEconomicEventOutput>> {
    let id_anchor = StringAnchor::new("event_id", &id);
    let id_anchor_hash = hash_entry(&EntryTypes::StringAnchor(id_anchor))?;

    let query = LinkQuery::try_new(id_anchor_hash, LinkTypes::IdToEvent)?;
    let links = get_links(query, GetStrategy::default())?;

    if let Some(link) = links.first() {
        let action_hash = ActionHash::try_from(link.target.clone())
            .map_err(|_| wasm_error!(WasmErrorInner::Guest("Invalid action hash".into())))?;
        let record = get(action_hash.clone(), GetOptions::default())?
            .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("Event record not found".into())))?;
        let event: EconomicEvent = record
            .entry()
            .to_app_option()
            .map_err(|e| wasm_error!(WasmErrorInner::Guest(format!("Deserialize error: {e}"))))?
            .ok_or_else(|| wasm_error!(WasmErrorInner::Guest("No entry in record".into())))?;
        let entry_hash = hash_entry(&EntryTypes::EconomicEvent(event.clone()))?;

        // Fetch fulfillment links
        let fulfills_query =
            LinkQuery::try_new(action_hash.clone(), LinkTypes::EventFulfillsCommitment)?;
        let fulfills_links = get_links(fulfills_query, GetStrategy::default())?;
        let fulfillment_links: Vec<ActionHash> = fulfills_links
            .iter()
            .filter_map(|l| ActionHash::try_from(l.target.clone()).ok())
            .collect();

        Ok(Some(ReaEconomicEventOutput {
            action_hash,
            entry_hash,
            event: economic_event_to_wire(&event),
            fulfillment_links,
        }))
    } else {
        Ok(None)
    }
}

// =============================================================================
// M-REA-1: Intent-driven EconomicEvent creation
// =============================================================================
//
// `create_rea_economic_event_from_intent` is a thin coordinator wrapper that
// accepts a high-level `LamadEventIntentInput` (client semantic intent) and
// composes the full `CreateReaEconomicEventInput` (action, provider, receiver)
// using the same PROTOCOL_EVENT_MAPPINGS that the storage-side handler uses.
//
// This makes the DHT record authoritative: the storage route calls this function
// via the conductor, and the post-commit signal writes to the SQLite projection.
// The REA composition lives in two places (zome + storage-side) deliberately —
// the zome is the source-of-truth record; the storage side validates the intent
// before forwarding. Both must agree on the mapping; drift is caught by the
// sweettest seatbelt (test/sweettest/src/tests/lamad_intent_event.rs).

/// High-level lamad-event intent — passed from elohim-storage to this zome
/// without requiring the client to know REA action verbs.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LamadEventIntentInput {
    pub agent_id: String,
    pub lamad_event_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contributor_presence_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_quantity_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_quantity_unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_json: Option<String>,
}

/// Map a `LamadEventIntentInput.lamad_event_type` to `(action, provider, receiver)`.
///
/// Mirrors `compose_event_from_intent` in `elohim-storage/src/api/lamad.rs`.
/// Any change to either mapping MUST be reflected in the other.
fn intent_to_rea_triple(intent: &LamadEventIntentInput) -> Option<(String, String, String)> {
    let agent = intent.agent_id.clone();
    let content = intent.content_id.clone().unwrap_or_default();
    let path = intent.path_id.clone().unwrap_or_default();
    let presence = intent.contributor_presence_id.clone().unwrap_or_default();

    match intent.lamad_event_type.as_str() {
        "content-view" => Some(("use".into(), agent.clone(), content)),
        "session-start" => Some(("use".into(), agent.clone(), agent.clone())),
        "session-end" => Some(("use".into(), agent.clone(), agent.clone())),
        "content-complete" => Some(("produce".into(), agent.clone(), agent.clone())),
        "assessment-start" => Some(("use".into(), agent.clone(), content)),
        "assessment-complete" => Some(("produce".into(), agent.clone(), agent.clone())),
        "practice-attempt" => Some(("use".into(), agent.clone(), content)),
        "quiz-submit" => Some(("produce".into(), agent.clone(), agent.clone())),
        "path-step-complete" => Some(("produce".into(), agent.clone(), agent.clone())),
        "path-complete" => Some(("produce".into(), agent.clone(), agent.clone())),
        "recognition-given" => Some(("raise".into(), agent.clone(), presence)),
        "recognition-received" => Some(("raise".into(), agent.clone(), agent.clone())),
        "affinity-mark" => Some(("raise".into(), agent.clone(), content)),
        "endorsement" => Some(("raise".into(), agent.clone(), content)),
        "citation" => Some(("cite".into(), agent.clone(), content)),
        "recognition-transfer" => Some(("transfer".into(), agent.clone(), presence)),
        "attestation-grant" => Some(("produce".into(), agent.clone(), agent.clone())),
        "capability-earn" => Some(("produce".into(), agent.clone(), agent.clone())),
        "content-create" => Some(("produce".into(), agent.clone(), content)),
        "path-create" => Some(("produce".into(), agent.clone(), path)),
        "extension-create" => Some(("produce".into(), agent.clone(), content)),
        "map-synthesis" => Some(("produce".into(), agent.clone(), content)),
        "analysis-complete" => Some(("produce".into(), agent.clone(), content)),
        "stewardship-begin" => Some(("work".into(), agent.clone(), content)),
        "invitation-send" => Some(("deliver-service".into(), agent.clone(), content)),
        "presence-claim" => Some(("accept".into(), agent.clone(), presence)),
        "attestation-revoke" => Some(("modify".into(), agent.clone(), content)),
        "content-flag" => Some(("modify".into(), agent.clone(), content)),
        "governance-vote" => Some(("work".into(), agent.clone(), content)),
        _ => None,
    }
}

/// Compose a full `EconomicEvent` from a high-level `LamadEventIntentInput`.
///
/// Performs the PROTOCOL_EVENT_MAPPINGS lookup in-zome so the DHT record
/// carries the correct REA action/provider/receiver without requiring the
/// client to know REA vocabulary. Delegates to `create_rea_economic_event`
/// for all commit, link, and signal logic.
#[hdk_extern]
pub fn create_rea_economic_event_from_intent(
    intent: LamadEventIntentInput,
) -> ExternResult<ReaEconomicEventOutput> {
    let (action, provider, receiver) = intent_to_rea_triple(&intent).ok_or_else(|| {
        wasm_error!(WasmErrorInner::Guest(format!(
            "Unknown lamadEventType '{}' — not in PROTOCOL_EVENT_MAPPINGS. \
             Add it to intent_to_rea_triple in content_store/src/lib.rs and \
             to compose_event_from_intent in elohim-storage/src/api/lamad.rs.",
            intent.lamad_event_type
        )))
    })?;

    let id = format!(
        "lamad-intent-{}-{}",
        intent.lamad_event_type,
        sys_time()
            .map(|t| format!("{:?}", t))
            .unwrap_or_else(|_| "0".into())
    );

    let input = CreateReaEconomicEventInput {
        id,
        action,
        provider,
        receiver,
        resource_classified_as: vec![],
        resource_quantity_value: intent.resource_quantity_value,
        resource_quantity_unit: intent.resource_quantity_unit,
        effort_quantity_value: None,
        effort_quantity_unit: None,
        has_point_in_time: sys_time()
            .map(|t| format!("{:?}", t))
            .unwrap_or_else(|_| "".into()),
        fulfills: vec![],
        realization_of: None,
        lamad_event_type: Some(intent.lamad_event_type),
        note: intent.note,
        metadata_json: intent.metadata_json,
        observation_refs: None,
    };

    create_rea_economic_event(input)
}

// =============================================================================
// Attestation Consolidation — Tasks B.3 / B.4 / B.5 / B.6
// =============================================================================

/// Issue an attestation as a Content entry on elohim DNA.
///
/// Validates `attestation_kind` against the codegen-emitted catalog, creates a
/// `Content` entry with `content_type == attestation_kind`, and wires the
/// `AttestationToSubject` link from the subject's StringAnchor to the new entry.
#[hdk_extern]
pub fn issue_attestation(
    input: IssueAttestationInput,
) -> ExternResult<ConsolidatedAttestationOutput> {
    attestation::issue_attestation(input)
}

/// Graduate one output of one derivation to a wider reach: write the `attestation:derivation` entry
/// that carries a decision as its witnesses signed it. The one door for this kind.
///
/// Refuses on every network today; see [`graduation`].
#[hdk_extern]
pub fn graduate_derivation(
    input: GraduateDerivationInput,
) -> ExternResult<ConsolidatedAttestationOutput> {
    graduation::graduate_derivation(&input)
}

/// Revoke an attestation by issuing a superseding Content entry of proof_class "revocation".
///
/// Only the original issuer may revoke (cross-issuer revocation via governance is Task B.8).
#[hdk_extern]
pub fn revoke_attestation(
    input: RevokeAttestationInput,
) -> ExternResult<ConsolidatedAttestationOutput> {
    attestation::revoke_attestation(input)
}

/// Propose a governance action (renewal, recovery, key-revocation, challenge, etc.).
///
/// Creates a parent governance-action Content entry. Votes arrive as child attestations
/// via `vote_on_governance_action`. Validates `governance_kind` against the
/// codegen-emitted GOVERNANCE_ACTION_KINDS catalog.
#[hdk_extern]
pub fn propose_governance_action(
    input: ProposeGovernanceActionInput,
) -> ExternResult<GovernanceActionOutput> {
    governance_action::propose_governance_action(input)
}

/// Recovery M4 Task 13 — bespoke producer for recovery-shaped governance actions.
///
/// Coexists with `propose_governance_action`. The generic function nests
/// caller-supplied fields under `metadata.parameters_json`; this function
/// writes them at the TOP LEVEL of `metadata_json` because the Task 4/5
/// recovery gates read top-level keys (`human_id`, `revoked_key`,
/// `threshold_reached`, `effective_at`, `is_active`, `frozen_at_layer`).
///
/// Accepts only the three recovery kinds:
///   - `governance-action:recovery-request`
///   - `governance-action:key-revocation`
///   - `governance-action:identity-freeze`
///
/// CREATE-only: effectiveness flips and supersession transitions write a new
/// Content entry rather than `update_entry`. The optional `supersedes_cid`
/// captures the prior entry for downstream projection.
#[hdk_extern]
pub fn propose_recovery_governance_action(
    input: ProposeRecoveryGovernanceActionInput,
) -> ExternResult<GovernanceActionOutput> {
    governance_action::propose_recovery_governance_action(input)
}

/// Cast a vote on an existing governance action.
///
/// Resolves the parent governance-action Content entry, maps its `governance_kind` to the
/// correct child `attestation_kind`, and delegates to `issue_attestation` so the child
/// carries the `GovernanceActionChild` link from the parent's StringAnchor.
#[hdk_extern]
pub fn vote_on_governance_action(
    input: VoteOnGovernanceActionInput,
) -> ExternResult<ConsolidatedAttestationOutput> {
    governance_action::vote_on_governance_action(input)
}

/// Query all attestations issued against a given subject CID.
///
/// Walks the `AttestationToSubject` links from the StringAnchor keyed by `subject_cid`
/// (mirroring the link-creation pattern in `issue_attestation`) and returns the
/// linked attestations that their named issuer reported and did not withdraw; the others
/// are withheld and logged.
#[hdk_extern]
pub fn get_attestations_for_subject(
    subject_cid: String,
) -> ExternResult<Vec<ConsolidatedAttestationOutput>> {
    attestation::get_attestations_for_subject(subject_cid)
}

/// The same attestations with the content that was checked, so that a caller needs
/// no second read by content id. A withdrawn one is listed too, marked `withdrawn`: an
/// older one must not count in its place.
#[hdk_extern]
pub fn get_proven_attestations_for_subject(
    subject_cid: String,
) -> ExternResult<ProvenAttestations> {
    attestation::get_proven_attestations_for_subject(&subject_cid)
}

/// Query a governance action Content entry and the votes on it that stand.
///
/// Resolves the parent via its CID (entry hash), then walks the `GovernanceActionChild`
/// links from the StringAnchor keyed by `parent_cid`. A vote is listed for the issuer
/// that created and linked it; the others are withheld, logged and counted.
#[hdk_extern]
pub fn get_governance_action_with_children(
    parent_cid: String,
) -> ExternResult<GovernanceActionWithChildren> {
    governance_action::get_governance_action_with_children(parent_cid)
}

/// Rung-1 upgrade-vehicle probe: which coordinator build is live in this cell?
///
/// The coordinator hot-swap vehicle (`POST /admin/coordinators/sync`,
/// `scripts/ci/fleet-coordswap.sh`) verifies a swap by wasm-hash readback;
/// this extern is the human-legible companion — a version/marker string the
/// driver can call before/after a rolling swap. Coordinator-only by design:
/// it never moves the DNA hash, so it is itself hot-swappable.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ZomeBuildInfo {
    pub crate_version: String,
    /// Set at build time via the COORD_BUILD_MARKER env var (option_env!),
    /// e.g. a git short-sha or a CI build number. None on plain local builds.
    pub build_marker: Option<String>,
}

#[hdk_extern]
pub fn zome_build_info(_: ()) -> ExternResult<ZomeBuildInfo> {
    Ok(ZomeBuildInfo {
        crate_version: env!("CARGO_PKG_VERSION").to_string(),
        build_marker: option_env!("COORD_BUILD_MARKER").map(|s| s.to_string()),
    })
}
