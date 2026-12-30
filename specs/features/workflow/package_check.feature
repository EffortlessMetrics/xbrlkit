@REQ-XK-WORKFLOW
@layer.workflow
@suite.synthetic
Feature: Package readiness inventory

  # The scenario checks the workspace CLI and exact sibling requirements offline.
  # Release qualification also verifies the archives with
  # `cargo publish --workspace --dry-run --locked --registry crates-io` (#506).

  @AC-XK-WORKFLOW-004
  @SCN-XK-WORKFLOW-006
  @speed.fast
  Scenario: Publishable inventory is namespaced and excludes private packages
    Given the workspace manifests declare their publication metadata
    When I inspect the publishable inventory
    Then every publishable package is namespaced and inherits release metadata
    And private packages are excluded from the publication inventory
    And the CLI version matches its publication metadata
