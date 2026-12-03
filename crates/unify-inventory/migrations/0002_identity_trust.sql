UPDATE inventory_installations
SET application = json_set(
    application,
    '$.identity_trust',
    CASE json_extract(application, '$.evidence')
        WHEN 'manifest' THEN 'explicit_mapping'
        WHEN 'app_stream_package' THEN 'catalog_matched'
        WHEN 'flatpak_application_ref' THEN 'provider_reported'
        ELSE 'unverified'
    END
);
