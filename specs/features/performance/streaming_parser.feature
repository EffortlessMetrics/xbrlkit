@alpha-active
@REQ-XK-PERFORMANCE
@layer.performance
@suite.synthetic
Feature: Streaming Parser for Large Files
  As an XBRL validator
  I want to validate large SEC filings without loading the document whole
  So that I can process 100MB+ files efficiently

  # The original scenarios asserted invented observations (a hardcoded 45MB
  # peak and a single fabricated fact). They now generate a real document,
  # parse it through the production streaming reader and assert what the
  # handler actually emitted. Peak-RSS measurement is not claimed.

  Background:
    Given the xbrlkit-stream crate is available

  @streaming @SCN-XK-STREAM-001 @AC-XK-STREAM-001
  @speed.fast
  Scenario: SCN-XK-STREAM-001 - Stream parse a large XBRL file
    Given an XBRL filing with 20000 facts
    When I validate it using the streaming parser
    Then all facts should be processed
    And the parser should read the document incrementally
    And context references should be validated

  @streaming @fallback @SCN-XK-STREAM-002 @AC-XK-STREAM-002
  @speed.fast
  Scenario: SCN-XK-STREAM-002 - Automatic fallback for small files
    Given an XBRL filing smaller than 10MB
    When I check if streaming is needed
    Then the DOM parser should be recommended
    And the streaming parser should be available as option

  @streaming @context @SCN-XK-STREAM-003 @AC-XK-STREAM-003
  @speed.fast
  Scenario: SCN-XK-STREAM-003 - Context completeness via streaming
    Given an XBRL filing with 1000 facts
    And some facts reference non-existent contexts
    When I run streaming context validation
    Then missing context references should be reported
    And each finding should identify its missing context

  @streaming @handler @SCN-XK-STREAM-004 @AC-XK-STREAM-004
  @speed.fast
  Scenario: SCN-XK-STREAM-004 - Custom fact handler
    Given a streaming parser with a custom handler
    When facts are encountered during parsing
    Then the handler should receive each fact
    And contexts should be collected
    And units should be available for reference
