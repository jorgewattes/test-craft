use crate::model::{example_preview, Instance, Question, ValidationExample};

/// Keep one preview, including errors, until its inputs change. Bounded storage
/// prevents browsing a large bank from accumulating rendered questions.
#[derive(Default)]
pub struct PreviewCache {
    entry: Option<Entry>,
    #[cfg(test)]
    renders: usize,
}

struct Entry {
    question: Question,
    seed: u64,
    example: Option<ValidationExample>,
    result: Result<Instance, String>,
}

impl PreviewCache {
    pub fn get(
        &mut self,
        question: &Question,
        seed: u64,
        example: Option<&ValidationExample>,
    ) -> &Result<Instance, String> {
        let valid = self.entry.as_ref().is_some_and(|entry| {
            entry.seed == seed && entry.question == *question && entry.example.as_ref() == example
        });
        if !valid {
            let result = match example {
                Some(example) => example_preview(question, example),
                None => crate::display_preview(question, seed),
            };
            self.entry = Some(Entry {
                question: question.clone(),
                seed,
                example: example.cloned(),
                result,
            });
            #[cfg(test)]
            {
                self.renders += 1;
            }
        }
        &self.entry.as_ref().unwrap().result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{examples, validate_with_example};

    #[test]
    fn reuses_previews_and_refreshes_after_edits_seeds_and_validation_examples() {
        let mut question = examples().questions.remove(0);
        let mut cache = PreviewCache::default();
        let expected = crate::display_preview(&question, 17);
        for _ in 0..20 {
            assert_eq!(cache.get(&question, 17, None), &expected);
        }
        assert_eq!(cache.renders, 1);
        assert_eq!(
            cache.get(&question, 18, None),
            &crate::display_preview(&question, 18)
        );
        assert_eq!(cache.renders, 2);
        question.text.push_str(" Texto editado.");
        assert!(cache
            .get(&question, 18, None)
            .as_ref()
            .unwrap()
            .text
            .ends_with(" Texto editado."));
        assert_eq!(cache.renders, 3);

        question.answers[1] = question.answers[0].clone();
        let (_, example) = validate_with_example(&question);
        let example = example.expect("duplicate alternatives produce a validation example");
        assert_eq!(
            cache.get(&question, 18, Some(&example)),
            &example_preview(&question, &example)
        );
        assert_eq!(cache.renders, 4);
        cache.get(&question, 18, Some(&example));
        assert_eq!(cache.renders, 4);
        cache.get(&question, 18, None);
        assert_eq!(cache.renders, 5);

        question.variables[0].decimals = 7;
        assert!(cache.get(&question, 18, None).is_err());
        cache.get(&question, 18, None);
        assert_eq!(cache.renders, 6);
        question.variables[0].decimals = 0;
        assert!(cache.get(&question, 18, None).is_ok());
        assert_eq!(cache.renders, 7);
    }
}
