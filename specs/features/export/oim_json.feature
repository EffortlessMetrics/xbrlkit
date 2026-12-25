@REQ-XK-EXPORT
@layer.workflow
@suite.synthetic
Feature: Canonical report JSON export

  @alpha-active
  @SCN-XK-EXPORT-001 @AC-XK-EXPORT-001
  @speed.fast
  Scenario: Export the canonical report as JSON with a receipt
    Given the fixture "synthetic/inline/ixds-single-file-01"
    When I export the canonical report to JSON
    Then the export report receipt is emitted
