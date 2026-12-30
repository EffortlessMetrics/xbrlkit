@REQ-XK-SEC-REQUIRED
@layer.sec
@suite.synthetic
Feature: SEC required facts validation

  @alpha-active
  @AC-XK-SEC-REQUIRED-001
  @SCN-XK-SEC-REQUIRED-001
  @speed.fast
  Scenario: Missing required fact detected and reported
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/missing-dei-facts"
    When I validate the filing
    Then the validation report contains rule "SEC.REQUIRED_FACT.DEI_ENTITYREGISTRANTNAME"

  @alpha-active
  @AC-XK-SEC-REQUIRED-002
  @SCN-XK-SEC-REQUIRED-002
  @speed.fast
  Scenario: All required facts present passes validation
    Given the profile pack "sec/efm-77/opco"
    And the fixture directory "synthetic/sec/required-facts/valid-dei-facts"
    When I validate the filing
    Then the validation report has no error findings

  @alpha-active
  @AC-XK-SEC-REQUIRED-003
  @SCN-XK-SEC-REQUIRED-003
  @speed.fast
  Scenario: A decoded profile without required prefix bindings is incompatible
    Given the fixture directory "synthetic/sec/required-facts/decoded-unmapped"
    When I validate the filing
    Then the validation report contains rule "SEC.PROFILE.REQUIRED_FACT_NAMESPACES"
    And the validation report does not contain rule "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"

  @alpha-active
  @AC-XK-SEC-REQUIRED-004
  @SCN-XK-SEC-REQUIRED-004
  @speed.fast
  Scenario: A lexical concept alone cannot establish a required namespace
    Given the fixture directory "synthetic/sec/required-facts/unexpanded-concept"
    When I validate the filing
    Then the validation report contains rule "SEC.REQUIRED_FACT.DEI_DOCUMENTTYPE"
    And the validation report does not contain rule "SEC.PROFILE.REQUIRED_FACT_NAMESPACES"
