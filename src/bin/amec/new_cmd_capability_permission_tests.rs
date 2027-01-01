use super::*;

#[test]
fn maps_opt_in_capabilities_and_deduplicates() {
    let caps = vec![
        "network".to_string(),
        "internet".to_string(),
        "camera".to_string(),
    ];
    assert_eq!(
        android_permissions_for_capabilities(&caps).unwrap(),
        vec!["android.permission.INTERNET", "android.permission.CAMERA"]
    );
    assert!(
        android_permissions_for_capabilities(&[])
            .unwrap()
            .is_empty()
    );
    assert!(android_permissions_for_capabilities(&["bogus".to_string()]).is_err());
}

#[test]
fn injects_permissions_before_application_tag() {
    let manifest = "<manifest>\n    <application android:label=\"App\">\n    </application>\n</manifest>\n";
    let perms = vec!["android.permission.INTERNET"];
    let updated = inject_manifest_permissions(manifest, &perms);
    assert!(
        updated.contains("<uses-permission android:name=\"android.permission.INTERNET\" />")
    );
    assert!(updated.find("uses-permission").unwrap() < updated.find("<application").unwrap());
    assert_eq!(inject_manifest_permissions(&updated, &perms), updated);
}
