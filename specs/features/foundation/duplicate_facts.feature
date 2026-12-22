@REQ-XK-DUPLICATES
@layer.standard
@suite.synthetic
Feature: Duplicate facts

  @alpha-active
  @AC-XK-DUPLICATES-001
  @SCN-XK-DUPLICATES-001
  @speed.fast
  Scenario: Consolidate consistent duplicates
    Given the fixture directory "synthetic/facts/consistent-duplicates-01"
    When I validate duplicate facts
    Then the validation report contains rule "XBRL.DUPLICATE_FACT.CONSISTENT"
    And the validation report does not contain rule "XBRL.DUPLICATE_FACT.INCONSISTENT"
    And the validation report has no error findings

  @alpha-active
  @AC-XK-DUPLICATES-002
  @SCN-XK-DUPLICATES-002
  @speed.fast
  Scenario: Accept overlapping precision intervals
    Given the fixture directory "synthetic/facts/precision-overlap-01"
    When I validate duplicate facts
    Then the validation report contains rule "XBRL.DUPLICATE_FACT.CONSISTENT"
    And the validation report does not contain rule "XBRL.DUPLICATE_FACT.INCONSISTENT"

  @alpha-active
  @AC-XK-DUPLICATES-003
  @SCN-XK-DUPLICATES-003
  @speed.fast
  Scenario: Reject a duplicate group with no common value
    Given the fixture directory "synthetic/facts/precision-conflict-01"
    When I validate duplicate facts
    Then the validation report contains rule "XBRL.DUPLICATE_FACT.INCONSISTENT"
    And the validation report does not contain rule "XBRL.DUPLICATE_FACT.CONSISTENT"
