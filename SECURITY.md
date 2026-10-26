# Security policy

## Reporting a vulnerability

Please do not report security issues in public issues or pull requests. Use
GitHub's private vulnerability reporting for this repository when it is
available. Otherwise, contact the repository maintainers through the contact
method listed on the repository profile and include the affected version, a
reproduction or proof of concept, and the impact you observed.

Please avoid attaching real user data, credentials, or unrelated private
information. We will acknowledge a report within five business days and aim to
provide an initial triage within ten business days. Fix timelines depend on
severity, reachability, and the availability of a safe fix; these targets are
not a guarantee of a release date.

## Supported versions

Before a stable 1.0 release, security fixes target the latest published
pre-release or stable version. Older versions may receive fixes when practical,
but are not guaranteed support. Once stable support branches are declared,
this section will list them explicitly.

## Scope

The Ame runtime, `.ame` parser/compiler, C ABI, host protocol, and bundled
examples are in scope. Reports involving third-party dependencies are in scope
when they affect Ame's use of that dependency. Social engineering, denial of
service requiring unreasonable resources, and vulnerabilities in applications
built with Ame but unrelated to Ame itself are out of scope.
