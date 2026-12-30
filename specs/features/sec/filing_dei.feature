@REQ-XK-SEC-DEI
@layer.sec
@suite.synthetic
Feature: Compare required filing identities with the submission header

  @alpha-active
  @AC-XK-SEC-DEI-001
  @SCN-XK-SEC-DEI-001
  @speed.fast
  Scenario: An operating company submits all required facts in the reporting context
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/filing"
    When I validate the filing
    Then the validation report has no error findings

  @alpha-active
  @AC-XK-SEC-DEI-002
  @SCN-XK-SEC-DEI-002
  @speed.fast
  Scenario: A nil DocumentType cannot supply a required value
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/filing"
    And the single filing edit in "synthetic/sec/required-facts/nil-document"
    When I validate the filing
    Then the validation report contains rule "SEC.DEI.NIL"

  @alpha-active
  @AC-XK-SEC-DEI-003
  @SCN-XK-SEC-DEI-003
  @speed.fast
  Scenario: DocumentType disagrees with the submission form
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/filing"
    And the single filing edit in "synthetic/sec/required-facts/wrong-form"
    When I validate the filing
    Then the validation report contains rule "SEC.DEI.DOCUMENT_TYPE"

  @alpha-active
  @AC-XK-SEC-DEI-004
  @SCN-XK-SEC-DEI-004
  @speed.fast
  Scenario: A segmented DocumentType does not supply the required duration
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/filing"
    And the single filing edit in "synthetic/sec/required-facts/product-context"
    When I validate the filing
    Then the validation report contains rule "SEC.DEI.REQUIRED_CONTEXT"

  @alpha-active
  @AC-XK-SEC-DEI-005
  @SCN-XK-SEC-DEI-005
  @speed.fast
  Scenario: A changed CIK disagrees independently with the context and header
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/filing"
    And the single filing edit in "synthetic/sec/required-facts/wrong-cik"
    When I validate the filing
    Then the validation report contains rule "SEC.DEI.CIK_CONTEXT"
    And the validation report contains rule "SEC.DEI.CIK_SUBMISSION"

  @alpha-active
  @AC-XK-SEC-DEI-006
  @SCN-XK-SEC-DEI-006
  @speed.fast
  Scenario: A different DocumentPeriodEndDate produces a warning
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/filing"
    And the single filing edit in "synthetic/sec/required-facts/period-warning"
    When I validate the filing
    Then the validation report contains rule "SEC.DEI.PERIOD_END"
    And the validation report has no error findings

  @alpha-active
  @AC-XK-SEC-DEI-007
  @SCN-XK-SEC-DEI-007
  @speed.fast
  Scenario: Raw fallback text cannot supply a formatted DocumentType
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/filing"
    And the single filing edit in "synthetic/sec/required-facts/unverified-format"
    When I validate the filing
    Then the validation report contains rule "SEC.REQUIRED_FACTS.VALUE_UNVERIFIED"

  @alpha-active
  @AC-XK-SEC-DEI-008
  @SCN-XK-SEC-DEI-008
  @speed.fast
  Scenario: A quarterly report omits annual and auditor facts
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/quarterly"
    When I validate the filing
    Then the validation report has no error findings

  @alpha-active
  @AC-XK-SEC-DEI-009
  @SCN-XK-SEC-DEI-009
  @speed.fast
  Scenario: An ordinary current report omits fiscal and annual facts
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/current-report"
    When I validate the filing
    Then the validation report has no error findings
