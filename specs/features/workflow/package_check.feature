@REQ-XK-WORKFLOW
@layer.workflow
@suite.synthetic
Feature: Package readiness inventory

  # Offline scenario: it inspects the workspace manifests that define the
  # publishable set. Archive building is not claimed here; native verification
  # is `cargo publish --workspace --dry-run --locked --registry crates-io` and
  # belongs to release qualification (#506).

  @AC-XK-WORKFLOW-004
  @SCN-XK-WORKFLOW-006
  @speed.fast
  Scenario: Publishable inventory is namespaced and excludes private packages
    Given the workspace manifests declare their publication metadata
    When I inspect the publishable inventory
    Then every publishable package is namespaced and inherits release metadata
    And private packages are excluded from the publication inventory
