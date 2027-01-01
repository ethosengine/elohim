// @generated automatically by Diesel CLI.

diesel::table! {
    apps (id) {
        id -> Text,
        name -> Text,
        description -> Nullable<Text>,
        created_at -> Text,
        enabled -> Integer,
    }
}

diesel::table! {
    comments (id) {
        id -> Text,
        h_app_id -> Text,
        content_id -> Text,
        human_id -> Text,
        body -> Text,
        reach -> Text,
        governance_state -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    collectives (id) {
        id -> Text,
        h_app_id -> Text,
        name -> Text,
        description -> Nullable<Text>,
        governance_layer -> Text,
        constitutional_parent_id -> Nullable<Text>,
        reach -> Text,
        metadata_json -> Nullable<Text>,
        created_by -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        dissolved_at -> Nullable<Text>,
        region -> Nullable<Text>,
        collective_cid -> Nullable<Text>,
        slug -> Nullable<Text>,
    }
}

diesel::table! {
    collective_participations (id) {
        id -> Text,
        h_app_id -> Text,
        collective_id -> Text,
        human_id -> Text,
        intimacy_level -> Text,
        role_context -> Nullable<Text>,
        governance_weight -> Float,
        consent_state -> Text,
        metadata_json -> Nullable<Text>,
        joined_at -> Text,
        updated_at -> Text,
        departed_at -> Nullable<Text>,
        member_cid -> Nullable<Text>,
        member_kind -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    content (id) {
        id -> Text,
        h_app_id -> Text,
        title -> Text,
        description -> Nullable<Text>,
        content_type -> Text,
        content_format -> Text,
        blob_cid -> Nullable<Text>,
        content_size_bytes -> Nullable<Integer>,
        metadata_json -> Nullable<Text>,
        reach -> Text,
        validation_status -> Text,
        created_by -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        content_body -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        p2p_published_at -> Nullable<Text>,
        server_blob_cid -> Nullable<Text>,
        crdt_converged_at -> Nullable<Text>,
        declared_head_action_hash -> Nullable<Text>,
        declared_head_at -> Nullable<BigInt>,
        canonical_declared_at -> Nullable<BigInt>,
        canonical_earned -> Nullable<Integer>,
        dht_anchor_state -> Nullable<Text>,
        dht_anchor_checked_at -> Nullable<Text>,
        canonical_link_hash -> Nullable<Text>,
    }
}

diesel::table! {
    content_mastery (id) {
        id -> Text,
        h_app_id -> Text,
        human_id -> Text,
        content_id -> Text,
        mastery_level -> Text,
        mastery_level_index -> Integer,
        freshness_score -> Float,
        needs_refresh -> Integer,
        engagement_count -> Integer,
        last_engagement_type -> Nullable<Text>,
        last_engagement_at -> Nullable<Text>,
        level_achieved_at -> Nullable<Text>,
        content_version_at_mastery -> Nullable<Text>,
        assessment_evidence_json -> Nullable<Text>,
        privileges_json -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    content_tags (h_app_id, content_id, tag) {
        h_app_id -> Text,
        content_id -> Text,
        tag -> Text,
    }
}

diesel::table! {
    contributor_presences (id) {
        id -> Text,
        h_app_id -> Text,
        display_name -> Text,
        presence_state -> Text,
        external_identifiers_json -> Nullable<Text>,
        establishing_content_ids_json -> Text,
        affinity_total -> Float,
        unique_engagers -> Integer,
        citation_count -> Integer,
        recognition_score -> Float,
        recognition_by_content_json -> Nullable<Text>,
        last_recognition_at -> Nullable<Text>,
        steward_id -> Nullable<Text>,
        stewardship_started_at -> Nullable<Text>,
        stewardship_commitment_id -> Nullable<Text>,
        stewardship_quality_score -> Nullable<Float>,
        claim_initiated_at -> Nullable<Text>,
        claim_verified_at -> Nullable<Text>,
        claim_verification_method -> Nullable<Text>,
        claim_evidence_json -> Nullable<Text>,
        claimed_agent_id -> Nullable<Text>,
        claim_recognition_transferred_value -> Nullable<Float>,
        claim_facilitated_by -> Nullable<Text>,
        image -> Nullable<Text>,
        note -> Nullable<Text>,
        metadata_json -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    enum_registry (id) {
        id -> Integer,
        h_app_id -> Text,
        enum_name -> Text,
        enum_value -> Text,
        tier -> Text,
        added_by -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    economic_events (id) {
        id -> Text,
        h_app_id -> Text,
        action -> Text,
        provider -> Text,
        receiver -> Text,
        resource_conforms_to -> Nullable<Text>,
        resource_inventoried_as -> Nullable<Text>,
        resource_classified_as_json -> Nullable<Text>,
        resource_quantity_value -> Nullable<Float>,
        resource_quantity_unit -> Nullable<Text>,
        effort_quantity_value -> Nullable<Float>,
        effort_quantity_unit -> Nullable<Text>,
        has_point_in_time -> Text,
        has_duration -> Nullable<Text>,
        input_of -> Nullable<Text>,
        output_of -> Nullable<Text>,
        lamad_event_type -> Nullable<Text>,
        content_id -> Nullable<Text>,
        contributor_presence_id -> Nullable<Text>,
        path_id -> Nullable<Text>,
        triggered_by -> Nullable<Text>,
        state -> Text,
        note -> Nullable<Text>,
        metadata_json -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
        at_location -> Nullable<Text>,
        verified_at -> Nullable<Text>,
        scope_collab_cid -> Nullable<Text>,
        // REA compute-commitment back-reference (migration 2026-05-28-050000).
        // Nullable for backward compat; populated for events emitted under a
        // Mishpat::Commitment (compute-class action `delegates-compute`).
        // Used by DieselRateHistory for sliding-window rate queries.
        bounded_by -> Nullable<Text>,
        // DHT-signal tag for this event (migration 2026-06-10-010000).
        // Nullable; write-through projection of the DNA integrity field.
        substrate_signal -> Nullable<Text>,
    }
}

diesel::table! {
    human_relationships (id) {
        id -> Text,
        h_app_id -> Text,
        party_a_id -> Text,
        party_b_id -> Text,
        relationship_type -> Text,
        intimacy_level -> Text,
        is_bidirectional -> Integer,
        consent_given_by_a -> Integer,
        consent_given_by_b -> Integer,
        custody_enabled_by_a -> Integer,
        custody_enabled_by_b -> Integer,
        auto_custody_enabled -> Integer,
        emergency_access_enabled -> Integer,
        initiated_by -> Text,
        verified_at -> Nullable<Text>,
        governance_layer -> Nullable<Text>,
        reach -> Text,
        context_json -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        expires_at -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    node_account (id) {
        id -> Integer,
        identifier -> Text,
        display_name -> Nullable<Text>,
        human_id -> Text,
        agent_pub_key -> Text,
        verifier -> Nullable<Text>,
        secret_set_at -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    node_signin_sessions (token_digest) {
        token_digest -> Text,
        created_at_micros -> BigInt,
        expires_at_micros -> BigInt,
        source -> Text,
        proven_by -> Text,
        bound_key -> Nullable<Text>,
        bound_key_alg -> Nullable<Text>,
        bound_key_thumbprint -> Nullable<Text>,
    }
}

diesel::table! {
    local_sessions (id) {
        id -> Text,
        human_id -> Text,
        agent_pub_key -> Text,
        doorway_url -> Text,
        doorway_id -> Nullable<Text>,
        identifier -> Text,
        display_name -> Nullable<Text>,
        profile_image_hash -> Nullable<Text>,
        is_active -> Integer,
        created_at -> Text,
        updated_at -> Text,
        last_synced_at -> Nullable<Text>,
        bootstrap_url -> Nullable<Text>,
        session_intent_json -> Nullable<Text>,
        intent_set_at -> Nullable<Text>,
    }
}

diesel::table! {
    gate_decision_challenges (app_id, challenge_id) {
        app_id -> Text,
        challenge_id -> Text,
        challenged_decision_cid -> Text,
        challenger_id -> Text,
        grounds -> Text,
        summary -> Text,
        evidence_refs -> Text,
        filed_at -> Text,
        reach -> Text,
        dht_anchor_hash -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    challenge_outcomes (app_id, outcome_id) {
        app_id -> Text,
        outcome_id -> Text,
        challenge_cid -> Text,
        verdict -> Text,
        reviewer_consensus -> Text,
        reasoning_json -> Text,
        decided_at -> Text,
        indemnification_actions_json -> Text,
        dht_anchor_hash -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    peer_statuses (peer_id) {
        peer_id -> Text,
        status -> Text,
        general_pool_member -> Integer,
        accepting_stewardship_reserves -> Integer,
        archetype_class -> Nullable<Text>,
        timestamp -> BigInt,
        dht_anchor_hash -> Text,
        updated_at -> BigInt,
    }
}

diesel::table! {
    relationships (id) {
        id -> Text,
        h_app_id -> Text,
        source_id -> Text,
        target_id -> Text,
        relationship_type -> Text,
        confidence -> Float,
        inference_source -> Text,
        is_bidirectional -> Integer,
        inverse_relationship_id -> Nullable<Text>,
        provenance_chain_json -> Nullable<Text>,
        governance_layer -> Nullable<Text>,
        reach -> Text,
        metadata_json -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    schedules (id) {
        id -> Text,
        h_app_id -> Text,
        entity_type -> Text,
        entity_id -> Text,
        scheduled_at -> Nullable<Text>,
        expires_at -> Nullable<Text>,
        rrule -> Nullable<Text>,
        last_occurred_at -> Nullable<Text>,
        next_occurrence_at -> Nullable<Text>,
        occurrence_count -> Integer,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    places (id) {
        id -> Text,
        h_app_id -> Text,
        dht_anchor_hash -> Text,
        name -> Text,
        place_type -> Text,
        constitutional_layer -> Text,
        h3_index -> Text,
        h3_resolution -> Integer,
        geometry_json -> Text,
        centroid_lat -> Double,
        centroid_lng -> Double,
        parent_place_id -> Nullable<Text>,
        osm_reference_json -> Nullable<Text>,
        carrying_capacity_json -> Text,
        governing_collective_id -> Nullable<Text>,
        status -> Text,
        created_by -> Text,
        created_at -> Text,
        updated_at -> Text,
        metadata_json -> Text,
    }
}

diesel::table! {
    spatial_contexts (id) {
        id -> Text,
        h_app_id -> Text,
        entity_type -> Text,
        entity_id -> Text,
        latitude -> Nullable<Double>,
        longitude -> Nullable<Double>,
        altitude -> Nullable<Double>,
        accuracy -> Nullable<Double>,
        h3_res5 -> Nullable<Text>,
        h3_res7 -> Nullable<Text>,
        h3_res9 -> Nullable<Text>,
        place_id -> Nullable<Text>,
        osm_type -> Nullable<Text>,
        osm_id -> Nullable<Integer>,
        label -> Nullable<Text>,
        context_type -> Text,
        geometry_json -> Nullable<Text>,
        metadata_json -> Nullable<Text>,
        observed_at -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        is_current -> Integer,
    }
}

diesel::table! {
    schema_version (rowid) {
        rowid -> Integer,
        version -> Integer,
    }
}

diesel::table! {
    shard_locations (shard_cid, peer_id) {
        shard_cid -> Text,
        peer_id -> Text,
        h_app_id -> Text,
        status -> Text,
        first_seen -> Text,
        last_verified -> Nullable<Text>,
    }
}

diesel::table! {
    shard_manifests (content_id, h_app_id) {
        content_id -> Text,
        h_app_id -> Text,
        blob_cid -> Text,
        byte_len -> BigInt,
        mime_type -> Text,
        profile_json -> Text,
        chunks_json -> Text,
        stripes_json -> Text,
        reach -> Text,
        author_id -> Nullable<Text>,
        created_at -> Text,
        verified_at -> Nullable<Text>,
    }
}

diesel::table! {
    stewardship_allocations (id) {
        id -> Text,
        h_app_id -> Text,
        content_id -> Text,
        steward_presence_id -> Text,
        allocation_ratio -> Float,
        allocation_method -> Text,
        contribution_type -> Text,
        contribution_evidence_json -> Nullable<Text>,
        governance_state -> Text,
        dispute_id -> Nullable<Text>,
        dispute_reason -> Nullable<Text>,
        disputed_at -> Nullable<Text>,
        disputed_by -> Nullable<Text>,
        negotiation_session_id -> Nullable<Text>,
        elohim_ratified_at -> Nullable<Text>,
        elohim_ratifier_id -> Nullable<Text>,
        effective_from -> Text,
        effective_until -> Nullable<Text>,
        superseded_by -> Nullable<Text>,
        recognition_accumulated -> Float,
        last_recognition_at -> Nullable<Text>,
        note -> Nullable<Text>,
        metadata_json -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    device_policies (id) {
        id -> Text,
        subject_id -> Text,
        device_id -> Nullable<Text>,
        author_id -> Text,
        author_tier -> Text,
        inherits_from -> Nullable<Text>,
        blocked_categories_json -> Text,
        blocked_hashes_json -> Text,
        age_rating_max -> Nullable<Text>,
        reach_level_max -> Nullable<Integer>,
        session_max_minutes -> Nullable<Integer>,
        daily_max_minutes -> Nullable<Integer>,
        time_windows_json -> Text,
        cooldown_minutes -> Nullable<Integer>,
        disabled_features_json -> Text,
        disabled_routes_json -> Text,
        require_approval_json -> Text,
        log_sessions -> Integer,
        log_categories -> Integer,
        log_policy_events -> Integer,
        retention_days -> Integer,
        subject_can_view -> Integer,
        effective_from -> Text,
        effective_until -> Nullable<Text>,
        version -> Integer,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    humans (id) {
        id -> Text,
        agent_pub_key -> Nullable<Text>,
        display_name -> Text,
        bio -> Nullable<Text>,
        affinities -> Text,
        profile_reach -> Text,
        location -> Nullable<Text>,
        profile_photo_url -> Nullable<Text>,
        h_app_id -> Text,
        created_at -> Text,
        updated_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
        household_id -> Nullable<Text>,
    }
}

diesel::table! {
    /// Custodian metrics snapshots — one row per custodian (upsert on report).
    ///
    /// Metric groups are stored as JSON TEXT blobs to stay within Diesel's
    /// 32-column limit. The service layer deserialises them into typed structs
    /// before building the CustodianMetricsView.
    custodian_metrics (custodian_id) {
        custodian_id -> Text,
        h_app_id -> Text,
        tier -> Integer,
        health_json -> Text,
        storage_json -> Text,
        bandwidth_json -> Text,
        computation_json -> Text,
        reputation_json -> Text,
        economic_json -> Text,
        collected_at -> BigInt,
        last_updated_at -> BigInt,
    }
}

diesel::table! {
    governance_dispositions (id) {
        id -> Text,
        human_id -> Text,
        risk_tolerance -> Float,
        change_openness -> Float,
        consensus_preference -> Float,
        priority_values -> Text,
        voting_pattern_summary -> Text,
        total_votes_cast -> Integer,
        total_challenges_filed -> Integer,
        total_signals_recorded -> Integer,
        dht_anchor_hash -> Nullable<Text>,
        last_computed_at -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    governance_signals (id) {
        id -> Text,
        entity_type -> Text,
        entity_id -> Text,
        human_id -> Text,
        signal_type -> Text,
        signal_value -> Text,
        mechanism_level -> Integer,
        proxy_elohim_id -> Nullable<Text>,
        created_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    governance_states (id) {
        id -> Text,
        entity_type -> Text,
        entity_id -> Text,
        reach -> Text,
        labels -> Text,
        voting_state -> Text,
        signal_count -> Integer,
        created_at -> Text,
        updated_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    challenges (id) {
        id -> Text,
        entity_type -> Text,
        entity_id -> Text,
        challenger_id -> Text,
        standing_basis -> Text,
        grounds_primary -> Text,
        grounds_secondary -> Nullable<Text>,
        evidence -> Text,
        requested_outcome -> Nullable<Text>,
        state -> Text,
        response_outcome -> Nullable<Text>,
        response_reasoning -> Nullable<Text>,
        response_actions -> Nullable<Text>,
        response_by -> Nullable<Text>,
        sets_precedent -> Integer,
        filed_at -> Text,
        acknowledged_at -> Nullable<Text>,
        response_deadline -> Text,
        responded_at -> Nullable<Text>,
        resolved_at -> Nullable<Text>,
        created_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    appeals (id) {
        id -> Text,
        challenge_id -> Text,
        appellant_id -> Text,
        grounds -> Text,
        additional_evidence -> Nullable<Text>,
        state -> Text,
        escalation_level -> Nullable<Text>,
        decision -> Nullable<Text>,
        decision_reasoning -> Nullable<Text>,
        decided_by -> Nullable<Text>,
        filed_at -> Text,
        decided_at -> Nullable<Text>,
        created_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    proposal_options (id) {
        id -> Text,
        proposal_id -> Text,
        label -> Text,
        description -> Text,
        position -> Integer,
        source -> Nullable<Text>,
        source_justification -> Nullable<Text>,
        created_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    ranked_votes (id) {
        id -> Text,
        proposal_id -> Text,
        human_id -> Text,
        option_id -> Text,
        rank -> Nullable<Integer>,
        score -> Nullable<Integer>,
        dots -> Nullable<Integer>,
        approved -> Nullable<Integer>,
        reasoning -> Nullable<Text>,
        proxy_elohim_id -> Nullable<Text>,
        proxy_justification -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    proposals (id) {
        id -> Text,
        content_id -> Text,
        proposer_presence_id -> Text,
        proposal_type -> Text,
        title -> Text,
        body -> Text,
        status -> Text,
        votes_for -> Integer,
        votes_against -> Integer,
        voting_anonymous -> Integer,
        created_at -> Text,
        updated_at -> Text,
        voting_mechanism -> Text,
        score_min -> Nullable<Integer>,
        score_max -> Nullable<Integer>,
        dots_per_voter -> Nullable<Integer>,
        quorum_percentage -> Nullable<Double>,
        passage_threshold -> Nullable<Double>,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    precedents (id) {
        id -> Text,
        content_id -> Text,
        principle -> Text,
        interpretation -> Text,
        established_by -> Text,
        created_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    discussions (id) {
        id -> Text,
        content_id -> Text,
        author_presence_id -> Text,
        body -> Text,
        parent_id -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    votes (id) {
        id -> Text,
        proposal_id -> Text,
        human_id -> Text,
        position -> Text,
        reason -> Nullable<Text>,
        anonymous -> Integer,
        created_at -> Text,
        updated_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    steward_affinity (id) {
        id -> Text,
        h_app_id -> Text,
        steward_id -> Text,
        content_id -> Text,
        affinity_score -> Float,
        source -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    steward_credentials (id) {
        id -> Text,
        presence_id -> Text,
        content_id -> Text,
        affinity_coefficient -> Float,
        credential_type -> Text,
        status -> Text,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    premium_gates (id) {
        id -> Text,
        steward_credential_id -> Text,
        steward_presence_id -> Text,
        gated_resource_type -> Text,
        gated_resource_ids -> Text,
        gate_title -> Text,
        gate_description -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    access_grants (id) {
        id -> Text,
        gate_id -> Text,
        grantee_presence_id -> Text,
        contributor_presence_id -> Nullable<Text>,
        granted_at -> Text,
        expires_at -> Nullable<Text>,
        status -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    contributor_dashboards (presence_id) {
        presence_id -> Text,
        total_contributions -> Integer,
        total_recognitions -> Integer,
        impact_score -> Float,
        last_contribution_at -> Nullable<Text>,
        updated_at -> Text,
    }
}

diesel::table! {
    rea_commitments (id) {
        id -> Text,
        h_app_id -> Text,
        action -> Text,
        provider -> Text,
        receiver -> Text,
        resource_conforms_to -> Nullable<Text>,
        resource_classified_as -> Nullable<Text>,
        resource_quantity_value -> Nullable<Float>,
        resource_quantity_unit -> Nullable<Text>,
        effort_quantity_value -> Nullable<Float>,
        effort_quantity_unit -> Nullable<Text>,
        has_beginning -> Nullable<Text>,
        has_end -> Nullable<Text>,
        due -> Nullable<Text>,
        clause_of -> Nullable<Text>,
        in_scope_of -> Nullable<Text>,
        medium_of_exchange_id -> Nullable<Text>,
        state -> Text,
        finished -> Integer,
        note -> Nullable<Text>,
        metadata_json -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    agreements (id) {
        id -> Text,
        h_app_id -> Text,
        name -> Nullable<Text>,
        note -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        metadata_json -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    stewarded_nodes (id) {
        id -> Text,
        display_name -> Text,
        claim_status -> Text,
        cpu_cores -> Integer,
        memory_gb -> Integer,
        storage_tb -> Double,
        bandwidth_mbps -> Integer,
        steward_tier -> Text,
        custodian_opt_in -> Integer,
        region -> Nullable<Text>,
        context_epr_id -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        h_app_id -> Text,
        created_at -> Text,
        updated_at -> Text,
        device_archetype_id -> Nullable<Text>,
        household_id -> Nullable<Text>,
        hostname -> Nullable<Text>,
        node_role -> Nullable<Text>,
        capability_level -> Nullable<Integer>,
        can_steward -> Integer,
        can_infer -> Integer,
        can_doorway -> Integer,
        signature -> Nullable<Text>,
        signed_at -> Nullable<Text>,
    }
}

diesel::table! {
    node_stewardship (node_id, human_id) {
        node_id -> Text,
        human_id -> Text,
        affinity_score -> Double,
        relationship -> Text,
        context_epr_id -> Nullable<Text>,
        granted_at -> Text,
    }
}

diesel::table! {
    knowledge_maps (id) {
        id -> Text,
        h_app_id -> Text,
        map_type -> Text,
        owner_id -> Text,
        title -> Text,
        description -> Nullable<Text>,
        subject_type -> Text,
        subject_id -> Text,
        subject_name -> Text,
        visibility -> Text,
        shared_with_json -> Nullable<Text>,
        nodes_json -> Text,
        path_ids_json -> Nullable<Text>,
        overall_affinity -> Float,
        content_graph_id -> Nullable<Text>,
        mastery_levels_json -> Nullable<Text>,
        goals_json -> Nullable<Text>,
        metadata_json -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    imagodei_observations (id) {
        id -> Text,
        h_app_id -> Text,
        human_id -> Text,
        observed_at -> Text,
        observation_type -> Text,
        content -> Text,
        structured_signals_json -> Nullable<Text>,
        trust_delta -> Float,
        visibility_layer -> Text,
        originating_elohim -> Text,
        relevance_decay -> Float,
        superseded_by -> Nullable<Text>,
        created_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    statements (id) {
        id -> Text,
        entity_type -> Text,
        entity_id -> Text,
        human_id -> Text,
        text -> Text,
        agree_count -> Integer,
        disagree_count -> Integer,
        pass_count -> Integer,
        group_id -> Nullable<Text>,
        is_bridging -> Integer,
        created_at -> Text,
        dht_anchor_hash -> Nullable<Text>,
    }
}

diesel::table! {
    hazards (id) {
        id -> Text,
        h_app_id -> Text,
        place_id -> Text,
        hazard_type -> Text,
        severity -> Text,
        title -> Text,
        description -> Text,
        reported_at -> Text,
        projected_onset -> Nullable<Text>,
        projected_end -> Nullable<Text>,
        actual_onset -> Nullable<Text>,
        resolved_at -> Nullable<Text>,
        affected_h3_cells -> Text,
        radius_km -> Nullable<Double>,
        source -> Text,
        source_reference -> Nullable<Text>,
        metadata_json -> Text,
        status -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    risk_alerts (id) {
        id -> Text,
        h_app_id -> Text,
        place_id -> Text,
        alert_type -> Text,
        severity -> Text,
        title -> Text,
        description -> Text,
        trigger_hazard_id -> Nullable<Text>,
        trigger_data_json -> Text,
        triggered_at -> Text,
        lead_time_hours -> Nullable<Double>,
        expires_at -> Nullable<Text>,
        status -> Text,
        acknowledged_by -> Nullable<Text>,
        acknowledged_at -> Nullable<Text>,
        resolved_at -> Nullable<Text>,
        escalated_to -> Nullable<Text>,
        metadata_json -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    token_mint_events (id) {
        id -> Text,
        h_app_id -> Text,
        amount -> Float,
        provenance_event_id -> Text,
        mint_tier -> Text,
        source_epr_id -> Text,
        agent_id -> Text,
        constitutional_context -> Nullable<Text>,
        elohim_attestation -> Nullable<Text>,
        reasoning_trace -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    token_balances (agent_id, h_app_id, governance_layer) {
        agent_id -> Text,
        h_app_id -> Text,
        governance_layer -> Text,
        balance -> Float,
        total_minted -> Float,
        total_transferred_in -> Float,
        total_transferred_out -> Float,
        last_activity_at -> Text,
        created_at -> Text,
    }
}

diesel::table! {
    token_transfers (id) {
        id -> Text,
        h_app_id -> Text,
        from_agent -> Text,
        to_agent -> Text,
        amount -> Float,
        governance_layer -> Text,
        note -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
    }
}

diesel::table! {
    responsibility_demand_configs (id) {
        id -> Text,
        h_app_id -> Text,
        governance_layer -> Text,
        dignity_floor -> Float,
        median_estimate -> Float,
        soft_ceiling_multiplier -> Float,
        hard_ceiling_multiplier -> Float,
        social_contract_health -> Float,
        enforcement_active -> Integer,
        ratified_by -> Nullable<Text>,
        ratified_at -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    token_decay_events (id) {
        id -> Text,
        h_app_id -> Text,
        agent_id -> Text,
        governance_layer -> Text,
        balance_before -> Float,
        balance_after -> Float,
        decay_amount -> Float,
        obligation_level -> Text,
        dignity_floor -> Float,
        created_at -> Text,
    }
}

diesel::table! {
    observation_sessions (id) {
        id -> Text,
        started_at -> Text,
        ended_at -> Nullable<Text>,
        ttl_seconds -> Integer,
        source -> Text,
        metadata_json -> Nullable<Text>,
        report_content_id -> Nullable<Text>,
    }
}

diesel::table! {
    observation_entries (id) {
        id -> Integer,
        session_id -> Text,
        timestamp -> Text,
        origin -> Text,
        category -> Text,
        severity -> Text,
        method -> Nullable<Text>,
        path -> Nullable<Text>,
        status_code -> Nullable<Integer>,
        message -> Text,
        context_json -> Nullable<Text>,
    }
}

diesel::joinable!(observation_entries -> observation_sessions (session_id));

// Observation/Event Layer — Stage 3 projection tables.
// See genesis/docs/content/elohim-protocol/architecture/2026-05-11-observation-event-layer-design.md
// All four tables are Category C (operational); source of truth is the iroh-blob log.

diesel::table! {
    observations (observer_cid, log_cid, log_offset) {
        observer_cid             -> Text,
        log_cid                  -> Text,
        log_offset               -> BigInt,
        observed_at              -> BigInt,
        seq                      -> BigInt,
        observation_kind         -> Text,
        subject_cid              -> Nullable<Text>,
        subject_kind             -> Nullable<Text>,
        payload_json             -> Text,
        observer_household_cid   -> Nullable<Text>,
        observer_collective_cid  -> Nullable<Text>,
        observer_region          -> Nullable<Text>,
        observer_archetype       -> Nullable<Text>,
        observer_compute_class   -> Nullable<Text>,
        signature_b64            -> Text,
    }
}

diesel::table! {
    observation_logs (observer_cid) {
        observer_cid     -> Text,
        latest_log_cid   -> Text,
        latest_offset    -> BigInt,
        retention_class  -> Text,
        last_attested_at -> Nullable<BigInt>,
    }
}

diesel::table! {
    observation_cursors (observer_cid, viewer_peer_id) {
        observer_cid          -> Text,
        viewer_peer_id        -> Text,
        last_projected_offset -> BigInt,
        last_seen_at          -> BigInt,
    }
}

// View — diversity rollup over `observations`. Source of truth: aggregation
// over the observations table. Classification: C.
diesel::table! {
    observation_diversity_summary (subject_cid, observation_kind) {
        subject_cid              -> Text,
        observation_kind         -> Text,
        distinct_agents          -> BigInt,
        distinct_households      -> BigInt,
        distinct_collectives     -> BigInt,
        distinct_regions         -> BigInt,
        distinct_archetypes      -> BigInt,
        distinct_compute_classes -> BigInt,
        total_count              -> BigInt,
        first_observed_at        -> BigInt,
        last_observed_at         -> BigInt,
    }
}

diesel::table! {
    audit_observations (id) {
        id               -> Integer,
        requested_at     -> BigInt,
        requester_cid    -> Text,
        subject_cid      -> Text,
        observation_kind -> Text,
        result_json      -> Text,
    }
}

diesel::table! {
    placement_gaps (id) {
        id -> Text,
        content_id -> Text,
        shard_cid -> Text,
        h_app_id -> Text,
        requested_steward_count -> Integer,
        achieved_steward_count -> Integer,
        contract_coverage -> Float,
        gap_kind -> Text,
        first_seen_at -> Text,
        last_seen_at -> Text,
    }
}

// Recovery Protocol Phase 2 — DHT projection tables (imagodei DNA)
// Source of truth: DHT. These tables are read-optimized projections.

diesel::table! {
    recovery_requests (dht_anchor_hash) {
        dht_anchor_hash -> Text,
        human_agent_pubkey -> Text,
        new_agent_pubkey -> Text,
        hosting_doorway_pubkey -> Text,
        proposed_authority_kind -> Text,
        proposed_authority_json -> Text,
        request_nonce -> Binary,
        human_id -> Nullable<Text>,
        required_witness_count -> Integer,
        created_at -> Text,
    }
}

diesel::table! {
    key_rotations (dht_anchor_hash) {
        dht_anchor_hash -> Text,
        human_agent_pubkey -> Text,
        new_agent_pubkey -> Text,
        superseded_agent_pubkey -> Text,
        recovery_request_hash -> Text,
        authority_kind -> Text,
        authority_json -> Text,
        rotated_at -> Text,
    }
}

// Recovery Protocol Phase 2 — M3 witness projection.
// Source of truth: DHT. HumanityWitness entries (linked via
// RecoveryRequestToHumanityWitness) are the notary. This table is a
// read-optimized projection rebuildable from signal replay.
diesel::table! {
    recovery_witnesses (dht_anchor_hash) {
        dht_anchor_hash -> Text,
        recovery_request_hash -> Text,
        witness_agent_id -> Text,
        human_id -> Text,
        note -> Nullable<Text>,
        submitted_at -> Text,
    }
}

// EPR Phase 3.5 — predecessor_records (trust-compute gradient back-prop store)
// Source of truth: libp2p gossip (Category C operational — durable across peer restarts).
// sealed_blob holds the dryoc-encrypted 2-of-2 predecessor payload (T11 crypto).

diesel::table! {
    predecessor_records (id) {
        id                  -> Integer,
        target_cid          -> Text,
        predecessor_peer_id -> Text,
        received_at         -> Text,
        sealed_blob         -> Binary,
    }
}

diesel::table! {
    peer_blob_inventory (peer_id, blob_cid) {
        peer_id            -> Text,
        blob_cid           -> Text,
        last_seen_at       -> Text,
        source             -> Text,
        sequence           -> BigInt,
        witness            -> Text,
    }
}

diesel::table! {
    peer_inventory_cursor (peer_id) {
        peer_id           -> Text,
        last_sequence     -> BigInt,
        last_updated      -> Text,
    }
}

// Category C, local — inventory envelopes under a scheme or epoch this build does
// not implement, retained opaque and bounded; never projected, never counted.
diesel::table! {
    held_envelopes (id) {
        id          -> Integer,
        topic       -> Text,
        reason      -> Text,
        bytes       -> Binary,
        received_at -> Text,
    }
}

// salvage_capacity (Phase 3) — Category C operational projection from the
// salvage-capacity gossip ('elohim/storage/salvage'). agent_cid-keyed.
diesel::table! {
    salvage_capacity (agent_cid) {
        agent_cid    -> Text,
        spare_bytes  -> BigInt,
        archetype    -> Text,
        last_seen_at -> Text,
        seq          -> BigInt,
    }
}

// EPR Phase 2B — peer_identity_bindings
// Source of truth: Holochain DHT (imagodei AgentPeerBinding entry — Task A.2).
// This table is a Category C operational projection rebuildable from signal replay.
// Timestamps stored as TEXT (ISO-8601) per elohim-storage conventions.

diesel::table! {
    peer_identity_bindings (peer_id, dht_anchor_hash) {
        peer_id          -> Text,
        agent_cid        -> Text,
        dht_anchor_hash  -> Text,
        valid_from       -> Text,
        valid_until      -> Nullable<Text>,
        observed_at      -> Text,
        source           -> Text,
        device_archetype -> Text,
        superseded_by    -> Nullable<Text>,
        // The cross-signature proof as it arrived, and THIS node's fail-closed
        // classification of it. Only `p2p::binding_proof_wire` can produce the
        // 'cross_signed' value; every other writer lands 'unverified'.
        // Read gates positive-match `= 'cross_signed'` — never `!= 'unverified'`.
        signature        -> Text,
        proof_status     -> Text,
    }
}

// doorway-federation-failover T2.2 — hosted_agent_bindings
// Source of truth: Holochain DHT (imagodei Category-A2 `hosted-at` LINK; no
// entry type — the payload rides the link tag). Read-optimized projection a
// SIBLING doorway consults to resolve a hosted user's home doorway.
// dht_anchor_hash = CreateLink ActionHash (the idempotency key).
diesel::table! {
    hosted_agent_bindings (dht_anchor_hash) {
        agent_pub_key    -> Text,
        doorway_id       -> Text,
        doorway_url      -> Text,
        installed_app_id -> Text,
        dht_anchor_hash  -> Text,
        bound_at         -> Text,
        observed_at      -> Text,
    }
}

// EPR Phase 3 — manifests projection (P3.2)
// Source of truth: Holochain DHT (Manifest entry, content_store_integrity zome).
// Category C operational projection rebuildable via signal replay.
// Timestamps stored as TEXT (ISO-8601) per elohim-storage conventions.

diesel::table! {
    manifests (cid) {
        cid             -> Text,
        manifest_kind   -> Text,
        pillar          -> Nullable<Text>,
        payload_json    -> Text,
        schema_ref      -> Nullable<Text>,
        signer_pubkey   -> Binary,
        created_at      -> Text,
        verified_at     -> Nullable<Text>,
        revision        -> Integer,
    }
}

// Recovery Protocol Phase 2 — M4 revocation projection tables.
// Source of truth: DHT (elohim DNA Content entries with content_type
// 'governance-action:key-revocation' + 'attestation:revocation-vote' children).
// These tables are read-optimized projections rebuildable via signal replay.

diesel::table! {
    recovery_flows (id) {
        id -> Text,
        dht_anchor_hash -> Binary,
        flow_kind -> Text,
        subject_human_id -> Text,
        initiated_by_cid -> Text,
        state -> Text,
        required_votes -> Integer,
        current_votes -> Integer,
        threshold_reached -> Integer,
        effective_at -> Nullable<Text>,
        closes_at -> Text,
        metadata_json -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    key_revocations (id) {
        id -> Text,
        dht_anchor_hash -> Binary,
        subject_human_id -> Text,
        revoked_key -> Text,
        trigger_type -> Text,
        reason -> Text,
        initiated_by_cid -> Text,
        required_votes -> Integer,
        current_votes -> Integer,
        threshold_reached -> Integer,
        effective_at -> Nullable<Text>,
        derived_compromise_at -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    revocation_votes (dht_anchor_hash) {
        dht_anchor_hash            -> Text,
        id                         -> Text,
        revocation_dht_anchor_hash -> Text,
        revocation_id              -> Text,
        steward_id                 -> Text,
        approved                   -> Integer,
        attestation                -> Text,
        voted_at                   -> Text,
    }
}

// Recovery M4 T21 — custodian_shares (local operational, Category C).
// Stores Shamir share bytes installed by the stewardship-rotation ceremony (T22).
// NOT a DHT projection; this table is the write target of the T22 extern.
diesel::table! {
    custodian_shares (id) {
        id                    -> Integer,
        governance_action_cid -> Text,
        custodian_cid         -> Text,
        share_index           -> Integer,
        share_data            -> Binary,
        share_blob_cid        -> Text,
        created_at            -> Text,
        superseded_at         -> Nullable<Text>,
    }
}

// Recovery Protocol Phase 2 — M5 portal host projection (imagodei PortalHost entry)
// Source of truth: Holochain DHT (PortalHost entry in imagodei DNA, Category A).
diesel::table! {
    portal_hosts (rowid) {
        rowid               -> Integer,
        human_id            -> Text,
        host_url            -> Text,
        label               -> Nullable<Text>,
        added_at            -> Text,
        last_reachable_at   -> Nullable<Text>,
        reach               -> Text,
        dht_anchor_hash     -> Text,
    }
}

// EPR storage layer — Phase 2a
// Source of truth: EPR atoms (self-notarized via content-derived CID + Ed25519).
// Timestamps stored as TEXT (ISO-8601). Binary blobs stored as Binary/BLOB.

diesel::table! {
    epr_atoms (cid) {
        cid -> Text,
        kind -> Text,
        schema_ref -> Text,
        schema_key -> Text,
        reach -> Text,
        issued_at -> Text,
        signer_cid -> Text,
        supersedes -> Nullable<Text>,
        canonical_bytes -> Binary,
        payload_bytes -> Binary,
        proof_bytes -> Binary,
        proof_algorithm -> Text,
        /// UTC ISO-8601 timestamp at which resolver-backed Ed25519 verify succeeded.
        /// NULL for atoms ingested before A.7 or whose signer has no timeline entry.
        verified_at -> Nullable<Text>,
        /// blake3-128-prefix of the 32-byte ed25519 pubkey that signed this atom
        /// (first 16 bytes = 32 hex chars). NULL when verified_at is NULL.
        verified_signer_fingerprint -> Nullable<Text>,
    }
}

diesel::table! {
    epr_coupling (epr_cid, leg) {
        epr_cid -> Text,
        leg -> Text,
        target_cid -> Text,
    }
}

diesel::table! {
    epr_claims (epr_cid, claim_cid) {
        epr_cid -> Text,
        claim_cid -> Text,
    }
}

diesel::table! {
    epr_supersedence (predecessor, successor) {
        predecessor -> Text,
        successor -> Text,
        attested_by -> Text,
        attested_at -> Text,
    }
}

// EPR Phase 3.5 — attention_tending (trust-compute gradient tending lifecycle cache)
// Source of truth: Holochain source-chain AttentionTending entries (Visibility::Private, T5/T9).
// Category C operational — recomputable from source-chain subgraph. Fast-read surface for
// aggregator (T16) and TTL sweep (services::tending::enforce_ttls).
diesel::table! {
    attention_tending (id) {
        id -> Integer,
        tending_cid -> Text,
        signer_pubkey -> Binary,
        classification -> Text,
        filter_subject_json -> Text,
        context_json -> Text,
        reason -> Nullable<Text>,
        ttl_seconds -> BigInt,
        created_at -> BigInt,
        last_tended_at -> BigInt,
        tended_at_history_json -> Text,
    }
}

// ===========================================================================
// Accountable correction (contract §§3, 7, 8) — all Category C/B operational.
// ===========================================================================

// Category C — rebuilt from the DHT. Unit of application = the OPERATION GROUP.
diesel::table! {
    feedback_application (generation_id, group_key) {
        generation_id -> Integer,
        group_key -> Text,
        status -> Text,
        contribution -> Integer,
        subject_pubkey -> Nullable<Binary>,
        max_included_at_micros -> Nullable<BigInt>,
        accepted -> Integer,
        attempts -> Integer,
        next_retry_at -> Nullable<Text>,
        applied_at -> Nullable<Text>,
        last_error -> Nullable<Text>,
        created_at -> Text,
    }
}

// Category C — one row per DISCOVERED ACT; identity is (origin DNA, action).
diesel::table! {
    feedback_application_member (generation_id, origin_dna_hash, action_hash) {
        generation_id -> Integer,
        origin_dna_hash -> Text,
        action_hash -> Text,
        group_key -> Text,
        member_status -> Text,
        member_role -> Text,
        author_pubkey -> Nullable<Binary>,
        action_timestamp_micros -> Nullable<BigInt>,
        last_error -> Nullable<Text>,
        discovered_at -> Text,
    }
}

// Category B — local durable INTENT; not rebuildable from the DHT.
diesel::table! {
    feedback_operations (operation_id) {
        operation_id -> Text,
        origin_dna_hash -> Text,
        submitting_cell_agent -> Text,
        request_bytes_cid -> Text,
        request_bytes -> Text,
        target_action_hash -> Text,
        signal_kind -> Text,
        standing_impact -> Text,
        vouch_kind -> Nullable<Text>,
        phase -> Text,
        evidence_action_hash -> Nullable<Text>,
        feedback_action_hash -> Nullable<Text>,
        status -> Text,
        last_error -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

// Category C — the durable subscription set discovery enumerates.
diesel::table! {
    feedback_subscriptions (member_kind, member_key) {
        member_kind -> Text,
        member_key -> Text,
        origin_dna_hash -> Text,
        source -> Text,
        added_at -> Text,
        last_visited_at -> Nullable<Text>,
        visit_count -> Integer,
    }
}

// Category C — the persisted FAIRNESS cursor (not a history high-water mark).
diesel::table! {
    feedback_rotation_cursor (id) {
        id -> Integer,
        cursor_kind -> Nullable<Text>,
        cursor_key -> Nullable<Text>,
        updated_at -> Text,
    }
}

// Category C — one (evaluator, pinned policy bytes) projection per row.
diesel::table! {
    standing_generations (generation_id) {
        generation_id -> Integer,
        evaluator_pubkey -> Binary,
        policy_manifest_cid -> Text,
        policy_bytes -> Text,
        status -> Text,
        created_at -> Text,
        published_at -> Nullable<Text>,
    }
}

// Category C — releases this peer's adoption controller has verified, in
// first-seen order. Read by the release retention pass.
diesel::table! {
    release_ledger (seq) {
        seq -> Integer,
        channel_id -> Text,
        release_cid -> Text,
        artifact_class -> Text,
        artifacts_json -> Text,
        first_seen_at -> Text,
    }
}

// Category C, local — which content rows THIS peer authored (local write
// paths only; rows that arrive from peers are never written here). Read by the
// heal-class re-author sweeps: a peer mints a DHT root only for a row it holds
// local authoring authority for.
diesel::table! {
    content_local_authorship (h_app_id, content_id) {
        h_app_id -> Text,
        content_id -> Text,
        authored_via -> Text,
        marked_at -> Text,
    }
}

// Category C, local — how each blob in this peer's blob store got here. Read
// by the retention pass to tell this peer's own bytes from bytes another peer
// placed and from bytes with no record.
diesel::table! {
    blob_arrivals (blob_cid, arrived_via, placed_by) {
        blob_cid -> Text,
        arrived_via -> Text,
        placed_by -> Text,
        named_for -> Nullable<Text>,
        arrived_at -> Text,
        withdrawn_at -> Nullable<Text>,
    }
}

// Category C, local — blobs the retention pass currently reads as this peer's
// own and named by nothing, with the consecutive-pass count.
diesel::table! {
    blob_unnamed_watch (blob_cid) {
        blob_cid -> Text,
        first_unnamed_at -> Text,
        passes -> Integer,
    }
}

// Category C — a generation's aggregate while it is still `building`.
diesel::table! {
    standing_generation_aggregate (generation_id, evaluator_pubkey, subject_pubkey) {
        generation_id -> Integer,
        evaluator_pubkey -> Binary,
        subject_pubkey -> Binary,
        debit_weight_sum -> Integer,
        last_signal_at_micros -> Nullable<BigInt>,
    }
}

// EPR Phase 3.5 — standing_view (trust-compute gradient standing projection)
// Source of truth: FeedbackSignal subgraph (Category C operational — recomputable).
// Per-evaluator derived view; different evaluators project different scores
// (pluralism property per brainstorm §4.2).
diesel::table! {
    standing_view (evaluator_pubkey, subject_pubkey) {
        evaluator_pubkey -> Binary,
        subject_pubkey -> Binary,
        score -> Text,
        debit_weight_sum -> Integer,
        last_signal_at -> Text,
        manifest_cid -> Text,
    }
}

// EPR Phase 2B — B.3: projector cursor (Category C operational)
diesel::table! {
    projector_cursor (pillar, kind) {
        pillar -> Text,
        kind -> Text,
        last_epr_cid -> Nullable<Text>,
        last_issued_at -> Nullable<Text>,
        updated_at -> Text,
    }
}

// Wave 3 M1 — translation_observations learning ledger (Category C operational).
// Source of truth: local write (valueflows-bridge call sites).
// Aggregated at M5 into upstream-contribution inventory + R&O compatibility report.
// See migration 2026-05-20-000000_translation_observations.
diesel::table! {
    translation_observations (id) {
        id -> Integer,
        observed_at -> Text,
        block_height -> Nullable<BigInt>,
        direction -> Text,
        vf_type -> Text,
        elohim_source -> Text,
        translation_kind -> Text,
        semantic_cost -> Text,
        ontological_commitment -> Nullable<Text>,
        client_capability -> Text,
        code_location -> Text,
        notes -> Nullable<Text>,
    }
}

// Phase 4 — projection_events append-only log
// Source of truth: DHT (EconomicEvent entry, content_store zome, action='ack-projection').
// Rebuildable from rea_projection signal stream. Category C operational.
diesel::table! {
    projection_events (id) {
        id                   -> Integer,
        blob_cid             -> Text,
        projector_agent_cid  -> Text,
        emitted_at           -> Text,
        source_action_hash   -> Text,
    }
}

diesel::joinable!(epr_coupling -> epr_atoms (epr_cid));
diesel::joinable!(epr_claims -> epr_atoms (epr_cid));

diesel::joinable!(collective_participations -> collectives (collective_id));
diesel::joinable!(content_tags -> content (content_id));
diesel::joinable!(node_stewardship -> stewarded_nodes (node_id));
diesel::joinable!(node_stewardship -> humans (human_id));

// Phase 12 of iroh parallel stack — permanent peer transport manifest schema.
// Graduated from Phase 10 cross_stack_peer_map (transition-bridge) to permanent structural
// schema per genesis/docs/content/elohim-protocol/architecture/2026-05-08-iroh-libp2p-complementarity.md
// lines 440-505.
diesel::table! {
    peer_transport_manifest (agent_cid) {
        agent_cid              -> Text,
        libp2p_peer_id         -> Nullable<Text>,
        iroh_node_id           -> Nullable<Text>,
        libp2p_addrs_json      -> Nullable<Text>,
        iroh_relays_json       -> Nullable<Text>,
        libp2p_supports_json   -> Nullable<Text>,
        iroh_supports_json     -> Nullable<Text>,
        discovery_methods_json -> Text,
        capability_level       -> Integer,
        last_observed          -> BigInt,
    }
}

// Source of truth: Holochain DHT (projection of attestation Content entries)
// Category A — consolidated unified attestation projection table.
diesel::table! {
    attestations (id) {
        id -> Text,
        dht_anchor_hash -> Binary,
        attestation_kind -> Text,
        subject_cid -> Text,
        subject_kind -> Text,
        issuer_cid -> Text,
        parent_governance_action_cid -> Nullable<Text>,
        vote_value -> Nullable<Text>,
        vote_weight -> Nullable<Text>,
        proof_class -> Text,
        proof_evidence_json -> Text,
        evidence_json -> Text,
        expires_at -> Nullable<Text>,
        supersedes_cid -> Nullable<Text>,
        revocation_reason -> Nullable<Text>,
        revoked_at -> Nullable<Text>,
        created_at -> Text,
        manifest_ref -> Text,
        title -> Text,
        description -> Nullable<Text>,
        decision_cid -> Nullable<Text>,
    }
}

// Source of truth: Holochain DHT (projection of governance-action Content entries)
// Category A — consolidated unified governance-action projection table.
diesel::table! {
    governance_actions (id) {
        id -> Text,
        dht_anchor_hash -> Binary,
        governance_kind -> Text,
        subject_cid -> Text,
        proposer_cid -> Text,
        threshold_json -> Text,
        eligibility_predicate_json -> Nullable<Text>,
        ballot_format -> Text,
        closes_at -> Text,
        parameters_json -> Nullable<Text>,
        title -> Text,
        description -> Nullable<Text>,
        created_at -> Text,
    }
}

// Source of truth: local (operational) — Category C derived from parent + children
// Rebuildable from governance_actions JOIN attestations at any time.
diesel::table! {
    governance_action_tally (parent_cid) {
        parent_cid -> Text,
        governance_kind -> Text,
        subject_cid -> Text,
        threshold_m -> Integer,
        threshold_n -> Nullable<Integer>,
        threshold_percentage -> Nullable<Double>,
        closes_at -> Text,
        current_approve_count -> Integer,
        current_reject_count -> Integer,
        current_abstain_count -> Integer,
        computed_status -> Text,
        last_child_at -> Nullable<Text>,
        rebuilt_at -> Text,
    }
}

// M-POLICY-1: AccumulationStatus projection (Category C operational).
// Source of truth: derived projection of GovernanceState × Content.contentType
// × Proposal? × Manifest(kind: pillar-projection, pillar: qahal).
// Reconstructable from governance_states + content + proposals + manifests at any time.
// Migration: 2026-05-28-010000_mechanism_selection
diesel::table! {
    mechanism_selection (entity_type, entity_id) {
        entity_type               -> Text,
        entity_id                 -> Text,
        level                     -> Integer,
        mechanism                 -> Text,
        render_target             -> Text,
        context_menu_only         -> Integer,
        allow_reactions           -> Integer,
        allow_graduated_feedback  -> Integer,
        active_proposal_id        -> Nullable<Text>,
        active_proposal_mechanism -> Nullable<Text>,
        policy_manifest_cid       -> Nullable<Text>,
        computed_at               -> Text,
    }
}

// Source of truth: derived projection of FeedbackSignal × Manifest(kind: standing-policy).
// Reconstructable from FeedbackSignal + manifests tables at any time.
// Migration: 2026-05-28-020000_content_engagement_stats
diesel::table! {
    content_engagement_stats (content_id, h_app_id) {
        content_id      -> Text,
        h_app_id        -> Text,
        views           -> Integer,
        completions     -> Integer,
        unique_viewers  -> Integer,
        completion_rate -> Double,
        computed_at     -> Text,
    }
}

// Source of truth: derived projection of EconomicEvent stream × HumanProgress per agent.
// Reconstructable from economic_events table filtered by provider + lamadEventType.
// Migration: 2026-05-28-030000_session_human_view
diesel::table! {
    session_human_view (agent_id, h_app_id) {
        agent_id            -> Text,
        h_app_id            -> Text,
        nodes_viewed        -> BigInt,
        nodes_with_affinity -> BigInt,
        paths_started       -> BigInt,
        paths_completed     -> BigInt,
        steps_completed     -> BigInt,
        journey_started_at  -> Nullable<Text>,
        computed_at         -> Text,
    }
}

// Source of truth: derived projection of SessionHumanView × Manifest{kind:'onboarding'}.
// active_prompts_json: JSON array of UpgradePromptItem objects.
// Migration: 2026-05-28-040000_upgrade_prompt_view
diesel::table! {
    upgrade_prompt_view (agent_id, h_app_id) {
        agent_id              -> Text,
        h_app_id              -> Text,
        active_prompts_json   -> Text,
        computed_at           -> Text,
    }
}

// Migration: 2026-05-28-000000_accumulation_status
diesel::table! {
    accumulation_status (entity_type, entity_id) {
        entity_type           -> Text,
        entity_id             -> Text,
        total_signals         -> Integer,
        unique_participants   -> Integer,
        consensus_strength    -> Double,
        status                -> Text,
        ready_for_sensemaking -> Integer,
        controversy_detected  -> Integer,
        settled               -> Integer,
        policy_manifest_cid   -> Nullable<Text>,
        computed_at           -> Text,
    }
}

// Operational sweep telemetry for mutuality audit service.
// Source of truth: local SQLite operational projection; rebuildable from Mishpat::Commitment DHT.
// No dht_anchor_hash — sweep telemetry, not notarized.
// Migration: 2026-05-28-100000_mutuality_audit_log
diesel::table! {
    mutuality_audit_log (id) {
        id -> Integer,
        commitment_cid -> Text,
        provider_dwelling_hub_id -> Text,
        recipient_dwelling_hub_id -> Text,
        reciprocity_status -> Text,
        days_since_authored -> Integer,
        grace_period_days -> Integer,
        signaled_at -> Nullable<Text>,
        swept_at -> Text,
    }
}

// Mishpat::Commitment projection — compute-bounds commitment cache (Category A, DHT projection).
// Source of truth: Holochain DHT (mishpat DNA Commitment entry). Populated from
// create_commitment post-commit signal. A NULL dht_anchor_hash means un-notarized.
// Migration: 2026-06-09-000000_mishpat_commitments
diesel::table! {
    mishpat_revocations (target_cid) {
        target_cid -> Text,
        revoked_at -> Nullable<Text>,
        issued_at -> Nullable<Text>,
        issue_outcome -> Nullable<Text>,
        signed_at -> Nullable<Text>,
        attempts -> Integer,
        last_attempt_at -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

// Migration: 2026-10-29-120000_mishpat_revocations (above).
diesel::table! {
    mishpat_commitments (cid) {
        cid -> Text,
        action -> Text,
        scope -> Text,
        provider -> Text,
        recipient -> Text,
        bounds_json -> Text,
        valid_from -> Text,
        valid_until -> Text,
        revoked_at -> Nullable<Text>,
        state -> Text,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

// Lens projection — `author-lens` Mishpat::Commitment cache (Category A, DHT projection).
// Source of truth: Holochain DHT (mishpat DNA Commitment entry, action='author-lens').
// Populated from the create_commitment post-commit signal (plan S3). A NULL
// dht_anchor_hash means un-notarized (forward index fail-closes on it). `cid` =
// Commitment entry_hash; `governs_epr` = EPR slug-id scope key (plan A3).
// Migration: 2026-06-27-120000_lenses
diesel::table! {
    lenses (cid) {
        cid -> Text,
        governs_epr -> Text,
        school -> Text,
        role -> Text,
        rule_json -> Text,
        telos_json -> Text,
        version_parent -> Nullable<Text>,
        revoked_at -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

// Identity-head projection — `binds-identity` Mishpat::Commitment cache (Category A
// DHT projection). Source of truth: Holochain DHT (mishpat DNA Commitment entry,
// action='binds-identity'). NULL dht_anchor_hash = un-notarized (the did:elohim head
// resolver fail-closes). `cid` = Commitment entry_hash; `head_key` = current head
// (the agent_cid); `chain_root` = stable identity-chain id.
// Migration: 2026-07-17-120000_identity_heads
diesel::table! {
    identity_heads (cid) {
        cid -> Text,
        chain_root -> Text,
        head_key -> Text,
        controllers_json -> Text,
        controller_policy_json -> Text,
        signed_at -> Text,
        revoked_at -> Nullable<Text>,
        successor_head_key -> Nullable<Text>,
        dht_anchor_hash -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

// Lens-market C-class fold-input tables (Category C operational; no dht_anchor_hash
// by design — affinity/contention are computed on read, spec §4.4). Hold the fold
// INPUTS (selections, verdicts); outputs are recomputed per request.
// Migration: 2026-06-27-130000_lens_market
diesel::table! {
    lens_selections (id) {
        id -> Text,
        lens_cid -> Text,
        selector_agent -> Text,
        epr_scope -> Text,
        selected_at -> Text,
    }
}

diesel::table! {
    lens_verdicts (id) {
        id -> Text,
        epr_scope -> Text,
        lens_cid -> Text,
        verdict -> Text,
        agent -> Text,
        created_at -> Text,
    }
}

// Migration: 2026-06-10-020000_concentration_snapshot
// Source of truth: NONE (Category C operational aggregate — see migration header;
// deliberately no dht_anchor_hash, spec §4.4).
diesel::table! {
    concentration_snapshots (id) {
        id -> Text,
        h_app_id -> Text,
        substrate_signal -> Text,
        governance_layer -> Text,
        n -> Integer,
        mu -> Float,
        ge -> Float,
        ge_squashed -> Float,
        top_share -> Float,
        gini -> Float,
        c_composite -> Float,
        alpha -> Float,
        top_q -> Float,
        computed_at -> Text,
    }
}

// DevicePin — airplane-mode-durable local want (Category B, agent-scoped). No dht_anchor_hash.
// Source of truth: local SQLite. Notarized shadow is a provide-content Commitment (Slice 2).
// Migration: 2026-06-07-000000_acquisition_pins
diesel::table! {
    acquisition_pins (id) {
        id -> Integer,
        agent_pub_key -> Text,
        head_ref -> Text,
        kind -> Text,
        closure_rule_json -> Nullable<Text>,
        priority -> Integer,
        status -> Text,
        created_at -> Text,
        updated_at -> Text,
        commitment_cid -> Nullable<Text>,
        // Migration: 2026-10-13-143107_acquisition_pin_readmit_backoff
        consecutive_retirements -> Integer,
        last_outcome -> Nullable<Text>,
        retired_at -> Nullable<Text>,
        round -> Integer,
        read_since_retired -> Integer,
        readmit_after -> Nullable<Text>,
        // Migration: 2027-01-01-200000_acquisition_pin_purpose
        purpose -> Text,
        woken_by_read -> Integer,
    }
}

// Sync-mode operational state (unified SyncGate — Category C, node-local).
// Source of truth: local (operational). Reconstruction default: mode='sync',
// network_class='unknown'. Migration: 2026-08-22-120000_sync_mode_state.
diesel::table! {
    sync_mode_state (id) {
        id -> Integer,
        mode -> Text,
        network_class -> Text,
        updated_at -> Text,
    }
}

// Bounded sync-mode transition audit log (Category C; capped ~500 rows).
diesel::table! {
    sync_mode_transitions (id) {
        id -> Integer,
        at -> Text,
        from_mode -> Text,
        to_mode -> Text,
        source -> Text,
        reason -> Text,
    }
}

diesel::table! {
    transport_links (iroh_node_id) {
        iroh_node_id -> Text,
        libp2p_peer_id -> Text,
        issued_at_ms -> BigInt,
        recorded_at -> Text,
    }
}

diesel::table! {
    held_unbound_claims (id) {
        id -> Integer,
        topic -> Text,
        author_peer -> Text,
        plane -> Text,
        gossipsub_source -> Nullable<Text>,
        bytes -> Binary,
        held_at_ms -> BigInt,
    }
}

diesel::table! {
    binding_confirmations (peer_id, dht_anchor_hash) {
        peer_id -> Text,
        dht_anchor_hash -> Text,
        agent_cid -> Text,
        valid_from -> Text,
        valid_until -> Nullable<Text>,
        confirmed_at -> Text,
    }
}

diesel::allow_tables_to_appear_in_same_query!(
    acquisition_pins,
    accumulation_status,
    content_engagement_stats,
    access_grants,
    agreements,
    attestations,
    attention_tending,
    appeals,
    apps,
    challenge_outcomes,
    challenges,
    comments,
    concentration_snapshots,
    collective_participations,
    collectives,
    content,
    content_local_authorship,
    content_mastery,
    content_tags,
    contributor_dashboards,
    contributor_presences,
    custodian_metrics,
    custodian_shares,
    device_policies,
    discussions,
    economic_events,
    enum_registry,
    epr_atoms,
    epr_claims,
    epr_coupling,
    epr_supersedence,
    gate_decision_challenges,
    governance_action_tally,
    governance_actions,
    governance_dispositions,
    governance_signals,
    governance_states,
    hazards,
    human_relationships,
    humans,
    imagodei_observations,
    knowledge_maps,
    lens_selections,
    lens_verdicts,
    lenses,
    local_sessions,
    manifests,
    mechanism_selection,
    mishpat_commitments,
    mishpat_revocations,
    mutuality_audit_log,
    node_account,
    node_signin_sessions,
    node_stewardship,
    audit_observations,
    observation_entries,
    observation_sessions,
    observations,
    observation_logs,
    observation_cursors,
    observation_diversity_summary,
    hosted_agent_bindings,
    peer_blob_inventory,
    peer_identity_bindings,
    peer_inventory_cursor,
    held_envelopes,
    peer_statuses,
    placement_gaps,
    portal_hosts,
    precedents,
    predecessor_records,
    premium_gates,
    proposal_options,
    projector_cursor,
    projection_events,
    proposals,
    peer_transport_manifest,
    transport_links,
    binding_confirmations,
    held_unbound_claims,
    ranked_votes,
    key_revocations,
    key_rotations,
    recovery_flows,
    rea_commitments,
    release_ledger,
    blob_arrivals,
    blob_unnamed_watch,
    recovery_requests,
    recovery_witnesses,
    relationships,
    revocation_votes,
    responsibility_demand_configs,
    risk_alerts,
    salvage_capacity,
    schema_version,
    schedules,
    shard_locations,
    shard_manifests,
    feedback_application,
    feedback_application_member,
    feedback_operations,
    feedback_rotation_cursor,
    feedback_subscriptions,
    standing_generation_aggregate,
    standing_generations,
    standing_view,
    statements,
    steward_affinity,
    steward_credentials,
    stewarded_nodes,
    stewardship_allocations,
    token_balances,
    token_decay_events,
    token_mint_events,
    token_transfers,
    session_human_view,
    translation_observations,
    upgrade_prompt_view,
    votes,
);
