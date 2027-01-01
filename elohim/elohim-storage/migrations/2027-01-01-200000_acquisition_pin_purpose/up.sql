-- What an acquisition pin is for: something this peer has promised to keep, or
-- something that was only asked for.
-- Source of truth: local (agent-scoped device pin, Category B, same as the row).
--
-- `/p2p/status.pull` counted every active pin together, so a want nobody here
-- had promised could turn `caughtUp` false for the minutes its retry budget
-- lasts. The rollup now answers for the promised pins and reports the others
-- beside them (`pull.requested`). Both kinds are fetched, bounded and retired
-- exactly alike; only the counting differs.
--
--   purpose         'promised'   somebody set the pin on purpose
--                                (`upsert_pin`).
--                   'requested'  the demand auto-pin authored it from a local
--                                read-miss (`record_demand_pin`).
--                   A read never changes the purpose of an existing pin. An
--                   explicit pin of the same head makes it 'promised'. A fetch
--                   changes nothing: a requested item that arrived stays
--                   'requested', so the promised total does not jump.
--   woken_by_read   1 while a promised pin that had been set aside (retired)
--                   is active again only because its head was read. That probe
--                   was asked for, so it is counted with the requested ones
--                   until the pin is fetched, retires again, is named by a
--                   peer's inventory, or is pinned again on purpose.
--
-- The default is 'promised', so a row written without naming a purpose counts
-- against the peer's answer rather than dropping out of it.
ALTER TABLE acquisition_pins ADD COLUMN purpose TEXT NOT NULL DEFAULT 'promised'
    CHECK (purpose IN ('promised', 'requested'));
ALTER TABLE acquisition_pins ADD COLUMN woken_by_read INTEGER NOT NULL DEFAULT 0;

-- Rows that exist already. The two writers stored the same values for a default
-- pin, and a later read overwrote the priority and closure rule of an explicit
-- one, so most old rows do not say which writer made them. In order:
--
--   1. A row the demand writer cannot have produced (a closure rule, another
--      priority, another kind or another agent) is 'promised'.
--   2. A row whose content is here now, or for which a public provide
--      commitment was authored, is 'promised': this peer holds it, and losing
--      it should show. It adds the same number to total and fetched.
--   3. What is left is ambiguous and not here: 'requested'. Calling these
--      promises would keep `caughtUp` false for wants this peer may never have
--      promised. The cost: an explicit default pin that never arrived is
--      counted under `pull.requested` until it is pinned again. It is still
--      fetched and still listed by GET /api/v1/pins with its purpose.
UPDATE acquisition_pins
   SET purpose = 'requested'
 WHERE closure_rule_json IS NULL
   AND priority = 1
   AND kind = 'item'
   AND agent_pub_key = 'local-device'
   AND commitment_cid IS NULL
   AND NOT EXISTS (SELECT 1 FROM content
                    WHERE content.h_app_id = 'lamad'
                      AND content.id = acquisition_pins.head_ref);
