use chrono::Utc;
use serde::Serialize;

#[derive(Serialize, Clone)]
pub struct Coding {
    pub system: &'static str,
    pub code: &'static str,
    pub display: &'static str,
}

#[derive(Serialize, Clone)]
pub struct CodeableConcept {
    pub coding: Vec<Coding>,
}

#[derive(Serialize, Clone)]
pub struct ValueQuantity {
    pub value: f64,
    pub unit: &'static str,
    pub system: &'static str,
    pub code: &'static str,
}

/// FHIR "subject" — who the observation is about (the patient).
#[derive(Serialize, Clone)]
pub struct Subject {
    pub display: String,
}

#[derive(Serialize, Clone)]
pub struct Observation {
    #[serde(rename = "resourceType")]
    pub resource_type: &'static str,
    pub status: &'static str,
    #[serde(rename = "effectiveDateTime")]
    pub effective_date_time: String,
    pub subject: Subject,
    pub code: CodeableConcept,
    #[serde(rename = "valueQuantity")]
    pub value_quantity: ValueQuantity,
}

/// LOINC 8867-4 — Heart rate
pub fn heart_rate_observation(bpm: f64, patient: &str) -> Observation {
    Observation {
        resource_type: "Observation",
        status: "final",
        effective_date_time: Utc::now().to_rfc3339(),
        subject: Subject { display: patient.to_string() },
        code: CodeableConcept {
            coding: vec![Coding {
                system: "http://loinc.org",
                code: "8867-4",
                display: "Heart rate",
            }],
        },
        value_quantity: ValueQuantity {
            value: bpm,
            unit: "beats/minute",
            system: "http://unitsofmeasure.org",
            code: "/min",
        },
    }
}

/// LOINC 2708-6 — Oxygen saturation
pub fn spo2_observation(pct: f64, patient: &str) -> Observation {
    Observation {
        resource_type: "Observation",
        status: "final",
        effective_date_time: Utc::now().to_rfc3339(),
        subject: Subject { display: patient.to_string() },
        code: CodeableConcept {
            coding: vec![Coding {
                system: "http://loinc.org",
                code: "2708-6",
                display: "Oxygen saturation",
            }],
        },
        value_quantity: ValueQuantity {
            value: pct,
            unit: "%",
            system: "http://unitsofmeasure.org",
            code: "%",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heart_rate_has_correct_loinc_and_shape() {
        let obs = heart_rate_observation(82.0, "SIM-001");
        assert_eq!(obs.resource_type, "Observation");
        assert_eq!(obs.code.coding[0].system, "http://loinc.org");
        assert_eq!(obs.code.coding[0].code, "8867-4");
        assert_eq!(obs.value_quantity.value, 82.0);
        assert_eq!(obs.subject.display, "SIM-001");
    }

    #[test]
    fn spo2_has_correct_loinc_and_shape() {
        let obs = spo2_observation(97.5, "ward-3");
        assert_eq!(obs.code.coding[0].code, "2708-6");
        assert_eq!(obs.value_quantity.unit, "%");
        assert_eq!(obs.subject.display, "ward-3");
    }

    #[test]
    fn serializes_to_valid_json_with_expected_fields() {
        let obs = heart_rate_observation(75.0, "SIM-001");
        let json = serde_json::to_string(&obs).unwrap();
        assert!(json.contains("\"resourceType\":\"Observation\""));
        assert!(json.contains("\"code\":\"8867-4\""));
        assert!(json.contains("\"subject\""));
    }
}
