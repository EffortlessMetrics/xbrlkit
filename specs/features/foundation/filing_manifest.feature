@REQ-XK-MANIFEST
@layer.standard
@suite.synthetic
Feature: Filing manifest

  @AC-XK-MANIFEST-001
  @SCN-XK-MANIFEST-001
  @speed.fast
  @alpha-active
  Scenario: Build a manifest from a minimal filing container
    Given the fixture "synthetic/filing/minimal-container-01"
    When I build the filing manifest
    Then the filing manifest receipt is emitted

  @AC-XK-MANIFEST-002
  @SCN-XK-MANIFEST-002
  @speed.fast
  @alpha-active
  Scenario: A terminated submission can list fewer documents than the header declares
    Given the fixture "synthetic/filing/co-registrants-01"
    When I build the filing manifest
    Then the filing manifest receipt is emitted
    And the receipt flags the document count shortfall and the manifest retains both filers
